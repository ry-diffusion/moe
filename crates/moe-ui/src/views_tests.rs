use std::collections::VecDeque;

use moe_proto::wire::StreamFrame;
use moe_proto::{Envelope, PROTOCOL, StreamOpened};

use super::*;

#[derive(Default)]
struct Fake {
    sent: Vec<Command>,
    frames: VecDeque<StreamFrame>,
    out: Vec<StreamFrame>,
}

impl Client for Fake {
    fn send(&mut self, cmd: Command) -> RequestId {
        self.sent.push(cmd);
        RequestId(self.sent.len() as u64)
    }
    fn poll(&mut self) -> Vec<Envelope> {
        Vec::new()
    }
    fn frames(&mut self) -> Vec<StreamFrame> {
        self.frames.drain(..).collect()
    }
    fn send_frame(&mut self, frame: StreamFrame) {
        self.out.push(frame);
    }
}

#[test]
fn one_view_is_looked_at_and_told_its_room_and_a_packet_is_taken_whole() {
    let (mut views, mut client) = (Views::default(), Fake::default());
    views.page = true;
    views.open = Some(3);
    views.room = Some(Size {
        width: 400,
        height: 800,
        scale: moe_kit::AGENT_PAGE_SCALE,
    });
    views.follow(&mut client, None, None, Some(3), views.room);
    let open = Command::OpenStream {
        port: 3,
        kind: Some("view".into()),
    };
    assert_eq!(client.sent, [Command::ListViews, open]);
    let reply = Reply::StreamOpened(StreamOpened {
        stream: 9,
        window: Some(65_536),
    });
    let event = Event::Reply {
        id: RequestId(2),
        reply,
    };
    views.heard(&Envelope {
        v: PROTOCOL,
        seq: 1,
        ts: 0,
        event,
    });
    views.follow(&mut client, None, None, Some(3), views.room);
    let said: Vec<u8> = client.out.iter().flat_map(|f| f.data.clone()).collect();
    assert!(said.starts_with(b"{\"Room\""), "the room is said first");

    let mut bytes = 3_u32.to_le_bytes().to_vec();
    bytes.extend([200, 0, 100, 0, 0xff, 0xd8]);
    client.frames.push_back(StreamFrame {
        stream: 9,
        seq: 0,
        data: bytes,
    });
    views.follow(&mut client, None, None, Some(3), views.room);
    assert!(views.next.is_none(), "one byte short");
    client.frames.push_back(StreamFrame {
        stream: 9,
        seq: 1,
        data: vec![0xd9],
    });
    views.follow(&mut client, None, None, Some(3), views.room);
    assert_eq!(
        views.next.as_ref().map(|(j, p)| (j.len(), *p)),
        Some((3, (200, 100)))
    );

    // The Host says where the others point only when it is asked, which is once the view is shared.
    let asked = |c: &Fake| {
        let said = c
            .out
            .iter()
            .map(|f| String::from_utf8_lossy(&f.data).into_owned());
        said.filter(|s| s.contains("Others")).count()
    };
    assert_eq!(asked(&client), 0);
    views.list = vec![ViewInfo {
        view: 3,
        shared: Some(moe_proto::ViewShare::default()),
        ..ViewInfo::default()
    }];
    let who = vec![Who {
        n: 1,
        name: "Ana".into(),
        at: Some((5_u8.into(), 6_u8.into())),
    }];
    let body = serde_json::to_vec(&who).unwrap();
    let mut data = (body.len() as u32 | WHO).to_le_bytes().to_vec();
    data.extend([200, 0, 100, 0]);
    data.extend(body);
    client.frames.push_back(StreamFrame {
        stream: 9,
        seq: 2,
        data,
    });
    assert!(
        views.follow(&mut client, None, None, Some(3), views.room),
        "it is drawn"
    );
    views.follow(&mut client, None, None, Some(3), views.room);
    assert_eq!(asked(&client), 1);
    assert_eq!((&views.others, views.others_in), (&who, (200, 100)));
    // Over the engine's surface that size is what the mouse is told in: here the page has room to its left and right.
    views.room = Some(Size {
        width: 400,
        height: 100,
        scale: 1.0,
    });
    views.surface = Some((3, NativeSurface::new()));
    assert_eq!(views.point(150.0, 50.0), (50.0, 50.0));
    views.follow(&mut client, None, None, None, views.room);
    assert!(views.others.is_empty() && client.sent.contains(&Command::CloseStream { stream: 9 }));
}
