//! The Design pane for a client (card MOE-1105, ADR 0026): `FigCraft` on this computer, or the project's own file. A document is one of those
//! it has open: a client's text never opens a file.

use base64::Engine as _;
use moe_core::design::{Comment, CommentOp};
use moe_figcraft::Source;
use moe_proto::{Command, Design, DesignComment, DesignComments, DesignDoc, DesignImage, DesignLayer, DesignLayers, DesignPage, DesignPageFrame, DesignReply, ErrorCode, MessageReply, ProtoError, Reason, Reply};

use crate::actor::HostHandle;
use crate::client_board::on;
use crate::client_write::{Answer, refuse};

/// A picture and its base64 fit in a frame of the connection (ADR 0104).
const PNG_MAX: usize = 700 * 1024;
const LAYERS_MAX: usize = 4_000;
const NAME_MAX: usize = 80;

pub(crate) async fn design_command(h: &HostHandle, cmd: &Command) -> Answer {
    let (project, want, act) = match cmd.clone() {
        Command::GetDesign { project, doc } => (project, doc, Act::Read),
        Command::RenderDesign { project, doc, frame, scale } => (project, Some(doc), Act::Render(frame, scale)),
        Command::GetDesignLayers { project, doc, frame } => (project, Some(doc), Act::Layers(frame)),
        Command::PickDesignLayer { project, doc, layer } => (project, Some(doc), Act::Pick(layer)),
        Command::AddDesignComment { project, doc, page, frame, x, y, text } => (project, Some(doc), Act::Comment(CommentOp::Add { page, frame, x, y, text: words(&text)? })),
        Command::ReplyDesignComment { project, doc, comment, text } => (project, Some(doc), Act::Comment(CommentOp::Reply { id: comment, text: words(&text)? })),
        Command::ResolveDesignComment { project, doc, comment, resolved } => (project, Some(doc), Act::Comment(CommentOp::Resolve { id: comment, resolved })),
        Command::PreviewDesign { project, doc } => (project, Some(doc), Act::Preview),
        other => return Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a design command", other.kind()))),
    };
    let dir = on(h, move |h| h.listed(&project)).await?;
    smol::unblock(move || {
        let source = Source::detect(&dir).map_err(failed)?;
        // A card's link may name the document by its file.
        let doc = match want {
            Some(w) => Some(source.docs().map_err(failed)?.into_iter().find(|d| d.id == w || d.path.as_ref().is_some_and(|p| p.as_os_str() == w.as_str())).map(|d| d.id).ok_or_else(|| refuse(ErrorCode::NotFound, Reason::DocumentNotFound, "the document is not open"))?),
            None => None,
        };
        act.run(&source, doc.as_deref())
    })
    .await
}

enum Act {
    Read,
    Render(i64, f32),
    Layers(i64),
    Pick(i64),
    Comment(CommentOp),
    Preview,
}

impl Act {
    fn run(self, source: &Source, doc: Option<&str>) -> Answer {
        let named = doc.unwrap_or_default();
        match self {
            Self::Read => {
                let r = source.read(doc).map_err(failed)?;
                Ok(Design {
                    docs: r.docs.into_iter().map(|d| DesignDoc { id: d.id, name: d.name, active: d.active }).collect(),
                    doc: r.doc,
                    revision: r.outline.revision,
                    current_page: r.outline.current_page,
                    pages: r.outline.pages.into_iter().map(|p| DesignPage { id: p.id, name: p.name, frames: p.frames.into_iter().map(|f| DesignPageFrame { id: f.id, name: f.name, width: f.width, height: f.height }).collect() }).collect(),
                    comments: comments(r.comments),
                    live: r.is_app,
                }
                .into())
            }
            Self::Render(frame, scale) => {
                let mut scale = if scale.is_finite() { scale.clamp(0.02, 4.) } else { 1. };
                for _ in 0..4 {
                    let png = source.render(named, frame, scale).map_err(failed)?;
                    if png.len() <= PNG_MAX {
                        return Ok(DesignImage { data: base64::engine::general_purpose::STANDARD.encode(&png), scale }.into());
                    }
                    scale *= ((PNG_MAX as f32 / png.len() as f32).sqrt() * 0.9).min(0.7);
                }
                Err(refuse(ErrorCode::NotAvailable, Reason::DesignUnavailable, "the picture is too large to send"))
            }
            Self::Layers(frame) => {
                let layers = source.layers(named, frame).map_err(failed)?;
                let truncated = layers.len() > LAYERS_MAX;
                let one = |l: moe_figcraft::Layer| DesignLayer { id: l.id, name: l.name.chars().take(NAME_MAX).collect(), kind: l.kind, x: l.x, y: l.y, w: l.w, h: l.h };
                Ok(DesignLayers { layers: layers.into_iter().take(LAYERS_MAX).map(one).collect(), truncated }.into())
            }
            Self::Pick(layer) => {
                source.select(named, layer).map_err(failed)?;
                Ok(MessageReply { message: source.layer_facts(named, layer).map_err(failed)? }.into())
            }
            Self::Comment(op) => Ok(DesignComments { comments: comments(source.comment(named, &op).map_err(failed)?) }.into()),
            Self::Preview => source.preview(named).map(|()| Reply::Ack).map_err(failed),
        }
    }
}

fn words(text: &str) -> Result<String, ProtoError> {
    let text = text.trim();
    if text.is_empty() { Err(refuse(ErrorCode::BadRequest, Reason::EmptyMessage, "the comment is empty")) } else { Ok(text.to_string()) }
}

fn failed(e: moe_figcraft::Error) -> ProtoError {
    refuse(ErrorCode::NotAvailable, Reason::DesignUnavailable, e.to_string())
}

fn comments(all: Vec<Comment>) -> Vec<DesignComment> {
    let reply = |r: moe_core::design::Reply| DesignReply { author: r.author, text: r.text, created: r.created };
    all.into_iter().map(|c| DesignComment { id: c.id, author: c.author, text: c.text, created: c.created, resolved: c.resolved, frame: c.frame, at: c.pos, replies: c.replies.into_iter().map(reply).collect() }).collect()
}
