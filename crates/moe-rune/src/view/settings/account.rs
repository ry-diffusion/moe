//! The person's account: who they are, how they come in, their computers and devices, and for the owner of the server the other people
//! (card MOE-1387). It is of the person and not of the Host, so nothing here is off for being far from it.

use moe_kit::button::{button, danger};
use moe_kit::controls::field;
use moe_kit::settings::{self as look, ends, group, line, mark, marked};
use moe_kit::{ACCOUNT_FIELD_W, FACE_LG, ROW_MAIN, SP_2, SP_4, icons};
use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
use serde_json::json;

use super::{State, bones, copies, faint, warns};
use crate::account::{self, Everybody, Given, Loss, Me, Person, Thing};
use crate::inside::{self, Doubt};
use crate::tree::unix_now;

/// The fields of the page: the person's own name, and the one of who is made ready.
const NAME: &str = "own/name";
const NEW: &str = "own/new";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let a = &s.account;
    let Some(me) = &a.me else {
        let Some(no) = &a.lost else {
            return vec![bones(k)];
        };
        let again = act(s, k, "set-own-again", i.t("own-again"), |s, _| {
            account::look(s);
        });
        let why = warns(k, account::why(s, no)).role("alert");
        return vec![col().w_full().gap(SP_2).child(why).child(ends([again]))];
    };
    let mut out = vec![who(s, k, me), ways(s, k, me)];
    out.push(computers(s, k, &me.machines));
    out.push(devices(s, k, &me.devices));
    if let Some(all) = &a.everybody {
        out.push(people(s, k, all));
        out.push(invites(s, k, all));
    }
    out
}

/// A button of the page. While a change is on its way all of them wait: what they are of may not be there after it.
fn dress(s: &State, words: String) -> Button {
    Button::new(words).disabled(s.account.busy)
}

fn act(
    s: &State,
    k: &Kit,
    key: &str,
    words: String,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    button(k, key, dress(s, words).on_press(act))
}

/// One that changes something with nothing to say but which.
fn sends(s: &State, k: &Kit, key: &str, words: String, what: &'static str, path: String) -> El {
    act(s, k, key, words, move |s, _| {
        account::change(s, "", (what, &path), None);
    })
}

fn who(s: &State, k: &Kit, me: &Me) -> El {
    let i = &s.i18n;
    let Some(who) = &me.account else {
        return row();
    };
    let photo = "/api/me/photo";
    let change = sends(
        s,
        k,
        "set-own-photo",
        i.t("own-photo"),
        "photo",
        photo.into(),
    );
    let none = who.photo.map(|_| {
        let words = i.t("own-photo-none");
        sends(s, k, "set-own-photo-none", words, "DELETE", photo.into())
    });
    let face = crate::commands::own_face(s, k, &who.name, FACE_LG);
    let buttons = ends(std::iter::once(change).chain(none));
    let top = row().w_full().gap(SP_4).items_center();
    let top = top.child(face).child(buttons.grow(1.0).shrink());

    let typed = s.settings.typed(NAME, &who.name).map(str::trim);
    let good = typed.is_some_and(|t| !t.is_empty());
    let send = |s: &mut State| {
        let name = s.settings.now(NAME, "").trim().to_string();
        if !name.is_empty() {
            let body = json!({ "name": name }).to_string();
            let to = ("PATCH", "/api/me");
            account::change(s, NAME, to, Some(&body));
        }
    };
    let save = typed.map(|_| {
        let look = dress(s, i.t("set-permissions-save"));
        let look = look
            .variant(ButtonVariant::Submit)
            .disabled(!good || s.account.busy);
        button(
            k,
            "set-own-save",
            look.on_press(move |s: &mut State| send(s)),
        )
    });
    let name = typing(s, k, NAME, i.t("own-name"), &who.name, send, save);
    group(k, "set-own-who", i.t("own-who"), None, vec![top, name])
}

/// A field and its button at the end, which is under it with no room.
fn typing(
    s: &State,
    k: &Kit,
    name: &'static str,
    label: String,
    had: &str,
    send: impl Fn(&mut State) + 'static,
    end: Option<El>,
) -> El {
    let had = had.to_string();
    let edit = s.settings.text(name, &had);
    let input = TextInput::new(&edit)
        .on_edit(move |s: &mut State| s.settings.edit(name, &had))
        .on_submit(move |s: &mut State, _: &mut Tx| send(s));
    let input = field(k, &label, input, None).key(format!("set-in-{name}"));
    let input = row().grow(1.0).shrink().min_w(ACCOUNT_FIELD_W).child(input);
    let line = row().w_full().gap(SP_2).flex_wrap().items_end();
    line.child(input).children(end)
}

fn ways(s: &State, k: &Kit, me: &Me) -> El {
    let i = &s.i18n;
    let finger = i.t("own-finger");
    // The last way in stays: without one nobody comes back.
    let alone = me.ways.len() + me.passkeys.len() < 2;
    let drop = |of: &Thing, path: &str| {
        let words = i.t("own-remove");
        let key = format!("set-own-way-{}", of.id);
        let path = format!("{path}/{}", of.id);
        (!alone).then(|| sends(s, k, &key, words, "DELETE", path))
    };
    let mut lines: Vec<El> = Vec::new();
    for way in &me.ways {
        let label = Some(way.label.clone()).filter(|l| !l.is_empty());
        let end = drop(way, "/api/ways");
        lines.push(line(k, site(&way.id).into(), label, end));
    }
    for key in &me.passkeys {
        let when = i.ta(
            "own-made",
            &[("when", super::remote::ago(s, key.at / 1000).into())],
        );
        let about = format!("{} · {when}", key.label);
        lines.push(line(
            k,
            finger.clone(),
            Some(about),
            drop(key, "/api/passkeys"),
        ));
    }
    let missing = me
        .offered
        .iter()
        .filter(|w| !me.ways.iter().any(|h| h.id == **w));
    let missing = missing.map(|way| {
        let words = i.ta("own-add", &[("what", site(way).into())]);
        let key = format!("set-own-add-{way}");
        let way = way.clone();
        act(s, k, &key, words, move |s, _| account::add_way(s, &way))
    });
    let mut more: Vec<El> = missing.collect();
    if s.account.finger {
        let words = i.ta("own-add", &[("what", finger.into())]);
        more.push(sends(
            s,
            k,
            "set-own-finger",
            words,
            "finger",
            String::new(),
        ));
    }
    if !more.is_empty() {
        lines.push(ends(more));
    }
    let hint = i.t(if me.ways.is_empty() && me.passkeys.is_empty() {
        "own-ways-none"
    } else if alone {
        "own-ways-one"
    } else {
        "own-ways-about"
    });
    group(k, "set-own-ways", i.t("own-ways"), Some(hint), lines)
}

/// What a site is called.
fn site(way: &str) -> &str {
    match way {
        "github" => "GitHub",
        "google" => "Google",
        other => other,
    }
}

fn computers(s: &State, k: &Kit, all: &[Thing]) -> El {
    let i = &s.i18n;
    let lines = all.iter().map(|m| {
        let about = if m.on {
            i.t("own-on")
        } else {
            i.ta(
                "own-off",
                &[("when", super::remote::ago(s, m.at / 1000).into())],
            )
        };
        let (id, name) = (m.id.clone(), m.label.clone());
        let key = format!("set-own-computer-{id}");
        let end = act(s, k, &key, i.t("own-remove"), move |s, _| {
            let (id, name) = (id.clone(), name.clone());
            inside::ask(s, Doubt::Account(Loss::Computer { id, name }));
        });
        let drawn = Some(mark(k, &icons::LAPTOP));
        marked(k, drawn, m.label.clone(), Some(about), Some(end))
    });
    let lines: Vec<El> = lines.collect();
    let hint = i.t(if lines.is_empty() {
        "own-computers-none"
    } else {
        "own-computers-about"
    });
    group(
        k,
        "set-own-computers",
        i.t("own-computers"),
        Some(hint),
        lines,
    )
}

fn devices(s: &State, k: &Kit, all: &[Thing]) -> El {
    let i = &s.i18n;
    let lines = all.iter().map(|d| {
        let key = format!("set-own-device-{}", d.id);
        let (about, end) = if d.here {
            let id = d.id.clone();
            let out = act(s, k, &key, i.t("own-out"), move |s, _| {
                account::leave(s, &id);
            });
            (i.t("own-here"), out)
        } else {
            let when = super::remote::ago(s, d.at / 1000);
            let path = format!("/api/devices/{}", d.id);
            let drop = sends(s, k, &key, i.t("own-remove"), "DELETE", path);
            (i.ta("own-used", &[("when", when.into())]), drop)
        };
        let phone = ["iPhone", "iPad", "Android"];
        let drawn = if phone.iter().any(|p| d.label.contains(p)) {
            &icons::DEVICE_MOBILE
        } else {
            &icons::GLOBE_SIMPLE
        };
        let drawn = Some(mark(k, drawn));
        marked(k, drawn, d.label.clone(), Some(about), Some(end))
    });
    let (title, hint) = (i.t("own-devices"), i.t("own-devices-about"));
    group(k, "set-own-devices", title, Some(hint), lines.collect())
}

/// How long a code still opens.
fn left(s: &State, until: i64) -> String {
    const HOUR: i64 = 60 * 60;
    let left = (until / 1000 - unix_now()).max(0);
    let (id, n) = if left >= 48 * HOUR {
        ("own-code-days", left / (24 * HOUR))
    } else {
        ("own-code-hours", (left / HOUR).max(1))
    };
    s.i18n.ta(id, &[("n", n.into())])
}

/// The code that was just made, for whoever it is.
fn given(s: &State, k: &Kit, of: Option<&str>) -> Option<El> {
    let i = &s.i18n;
    let Given { account, code } = s.account.given.as_ref()?;
    if account.as_deref() != of {
        return None;
    }
    let (a, b) = code.split_at_checked(5).unwrap_or((code, ""));
    let at = s.web.as_ref().map_or("", |(origin, _)| origin.as_str());
    let link = format!("{at}/account#code={code}");
    let shut = button(
        k,
        "set-own-given-close",
        Button::new(i.t("act-close")).on_press(|s: &mut State| s.account.given = None),
    );
    let copy = copies(k, "set-own-given-copy", i.t("own-code-link"), link);
    let says = i.t(if of.is_some() {
        "own-code-person"
    } else {
        "own-code-invite"
    });
    let whole = col().w_full().gap(SP_2).items_center().role("status");
    let whole = whole
        .child(
            look::code(k, &format!("{a}-{b}"))
                .selectable(true)
                .selection_color(k.selection()),
        )
        .child(faint(k, says))
        .child(ends([copy, shut]));
    Some(whole)
}

fn people(s: &State, k: &Kit, all: &Everybody) -> El {
    let i = &s.i18n;
    let mut lines: Vec<El> = Vec::new();
    for p in &all.accounts {
        lines.push(person(s, k, p));
        lines.extend(given(s, k, Some(&p.id)));
    }
    let ready = s
        .settings
        .typed(NEW, "")
        .is_some_and(|t| !t.trim().is_empty());
    let send = |s: &mut State| {
        let name = s.settings.now(NEW, "").trim().to_string();
        if !name.is_empty() {
            let body = json!({ "name": name }).to_string();
            let to = ("POST", "/api/accounts");
            account::change(s, NEW, to, Some(&body));
        }
    };
    let look = dress(s, i.t("own-person-new"));
    let look = look
        .disabled(!ready || s.account.busy)
        .on_press(move |s: &mut State| send(s));
    let make = Some(button(k, "set-own-new", look));
    lines.push(typing(s, k, NEW, i.t("own-person-name"), "", send, make));
    let hint = Some(i.t("own-people-about"));
    group(k, "set-own-people", i.t("own-people"), hint, lines)
}

fn person(s: &State, k: &Kit, p: &Person) -> El {
    let i = &s.i18n;
    let seen = match p.seen {
        Some(at) => i.ta(
            "own-used",
            &[("when", super::remote::ago(s, at / 1000).into())],
        ),
        None => i.t("own-person-never"),
    };
    let face = Some(moe_kit::tree::face(k, Some(&p.name), None, ROW_MAIN));
    if p.owner {
        let about = format!("{}. {seen}", i.t("own-person-owner"));
        return marked(k, face, p.name.clone(), Some(about), None);
    }
    let until = p.codes.last().map(|c| left(s, c.until));
    let about: Vec<String> = [seen].into_iter().chain(until).collect();
    let key = format!("set-own-code-{}", p.id);
    let path = format!("/api/accounts/{}/code", p.id);
    let code = sends(s, k, &key, i.t("own-code-new"), "POST", path);
    let ended = p.codes.iter().map(|c| {
        let path = format!("/api/codes/{}", c.id);
        let key = format!("set-own-end-{}", c.id);
        sends(s, k, &key, i.t("own-code-end"), "DELETE", path)
    });
    let (id, name) = (p.id.clone(), p.name.clone());
    let key = format!("set-own-erase-{id}");
    let erase = dress(s, i.t("own-person-erase")).on_press(move |s: &mut State| {
        let (id, name) = (id.clone(), name.clone());
        inside::ask(s, Doubt::Account(Loss::Person { id, name }));
    });
    let end = std::iter::once(code).chain(ended);
    let end = ends(end.chain([danger(k, &key, erase)]));
    marked(k, face, p.name.clone(), Some(about.join(". ")), Some(end))
}

fn invites(s: &State, k: &Kit, all: &Everybody) -> El {
    let i = &s.i18n;
    let key = "set-own-invite";
    let make = sends(
        s,
        k,
        key,
        i.t("own-invite-new"),
        "POST",
        "/api/invites".into(),
    );
    let mut lines = vec![ends([make])];
    lines.extend(given(s, k, None));
    lines.extend(all.invites.iter().map(|c| {
        let path = format!("/api/codes/{}", c.id);
        let key = format!("set-own-end-{}", c.id);
        let end = sends(s, k, &key, i.t("own-code-end"), "DELETE", path);
        line(
            k,
            i.t("own-invite-waits"),
            Some(left(s, c.until)),
            Some(end),
        )
    }));
    let hint = Some(i.t("own-invites-about"));
    group(k, "set-own-invites", i.t("own-invites"), hint, lines)
}
