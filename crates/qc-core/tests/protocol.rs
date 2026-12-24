//! Giao thức giữa giao diện và dịch vụ.

use qc_core::protocol::*;

fn scope() -> Scope {
    Scope { off: vec!['D', 'E'], excluded: vec!["C:\\Tạm".into(), "D:\\".into()] }
}

fn requests() -> Vec<Request> {
    vec![
        Request { id: 7, body: Ask::Search { limit: 50, utc_offset: -3600, text: "hóa đơn ext:pdf".into() } },
        Request { id: u32::MAX, body: Ask::Status },
        Request { id: 3, body: Ask::Scope(None) },
        Request { id: 4, body: Ask::Scope(Some(scope())) },
        Request {
            id: 0, body: Ask::Usage(vec![("D:\\Hóa đơn.pdf".into(), 1500), (b"C:\\\xED\xA0\x80".to_vec(), 1)])
        },
        Request { id: 9, body: Ask::Similar { utc_offset: 25200, text: "hoa dno".into() } },
        Request {
            id: 8,
            body: Ask::Content {
                utc_offset: 25200,
                text: "nd:abc".into(),
                folders: vec!["D:\\Tài liệu".into(), "C:\\".into()],
            },
        },
    ]
}

fn responses() -> Vec<Response> {
    let file = FileHit { path: "D:\\Kho\\Hóa đơn.pdf".into(), is_dir: false, size: 1 << 40, mtime: 1_700_000_000 };
    let odd = FileHit { path: b"D:\\\xED\xA0\x80".to_vec(), is_dir: true, size: 0, mtime: 0 };
    let drives = vec![
        DriveStatus { letter: 'C', state: DriveState::Ready, entries: 1_000_000, problem: String::new() },
        DriveStatus { letter: 'D', state: DriveState::Failed, entries: 0, problem: "không mở được".into() },
    ];
    vec![
        Response { id: 7, body: Answer::Files { total: 9_000_000, updating: true, hits: vec![file.clone(), odd] } },
        Response { id: 10, body: Answer::Candidates { total: 70_000, more: true, updating: true, files: vec![file] } },
        Response { id: 8, body: Answer::BadQuery("sai cú pháp".into()) },
        Response { id: 9, body: Answer::Status(drives) },
        Response {
            id: 5,
            body: Answer::Similar(vec![vec![("dno".into(), "đơn".into()), ("hao".into(), "hoa".into())], vec![]]),
        },
        Response { id: 4, body: Answer::Scope { scope: scope(), problem: "đầy ổ".into() } },
    ]
}

#[test]
fn messages_survive_a_round_trip() {
    for r in requests() {
        let frame = r.encode();
        assert_eq!(frame_len(frame[..4].try_into().unwrap()), Ok(frame.len() - 4));
        assert_eq!(Request::decode(&frame[4..]), Ok(r));
    }
    for r in responses() {
        assert_eq!(Response::decode(&r.encode()[4..]), Ok(r));
    }
}

#[test]
fn cut_or_padded_messages_are_refused() {
    for frame in requests().iter().map(Request::encode) {
        for end in 4..frame.len() {
            assert!(Request::decode(&frame[4..end]).is_err());
        }
        assert!(Request::decode(&[&frame[4..], &[0]].concat()).is_err());
    }
    for frame in responses().iter().map(Response::encode) {
        for end in 4..frame.len() {
            assert!(Response::decode(&frame[4..end]).is_err());
        }
    }
}

#[test]
fn changed_bytes_never_crash() {
    let frames =
        requests().iter().map(Request::encode).chain(responses().iter().map(Response::encode)).collect::<Vec<_>>();
    for frame in frames {
        for i in 4..frame.len() {
            for v in 0..=255 {
                let mut bad = frame[4..].to_vec();
                bad[i - 4] = v;
                let _ = (Request::decode(&bad), Response::decode(&bad));
            }
        }
    }
}

#[test]
fn oversized_frames_and_other_versions_are_refused() {
    assert_eq!(frame_len(0u32.to_le_bytes()), Err(BadMessage));
    assert_eq!(frame_len((MAX_FRAME as u32 + 1).to_le_bytes()), Err(BadMessage));
    let mut frame = requests()[0].encode();
    frame[4] = VERSION + 1;
    assert_eq!(Request::decode(&frame[4..]), Err(BadMessage));
}

#[test]
fn huge_result_lists_are_cut_to_fit_one_frame() {
    let hit = FileHit { path: vec![b'a'; 60_000], is_dir: false, size: 1, mtime: 1 };
    let r = Response { id: 1, body: Answer::Files { total: 200, updating: false, hits: vec![hit; 200] } };
    let frame = r.encode();
    assert!(frame.len() - 4 <= MAX_FRAME);
    let Ok(Response { body: Answer::Files { total: 200, hits, .. }, .. }) = Response::decode(&frame[4..]) else {
        panic!()
    };
    assert!((10..20).contains(&hits.len()));
}

#[test]
fn a_huge_usage_list_is_cut_to_fit_one_frame() {
    let frame = Request { id: 0, body: Ask::Usage(vec![(vec![b'a'; 60_000], 7); 500]) }.encode();
    assert!(frame.len() - 4 <= MAX_FRAME);
    let Ok(Request { body: Ask::Usage(list), .. }) = Request::decode(&frame[4..]) else { panic!() };
    assert!((10..20).contains(&list.len()));
}
