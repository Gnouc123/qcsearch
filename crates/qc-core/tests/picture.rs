//! Lời trao đổi với chương trình nhận dạng chữ và chương trình đọc PDF.

use qc_core::picture::{Ask, Reply};

#[test]
fn messages_survive_the_trip() {
    let asks = [
        Ask::Open { path: "D:\\Ảnh\\a.png".into(), letters: 7 },
        Ask::Page(3),
        Ask::Words("D:\\Hợp đồng.pdf".into()),
        Ask::More,
        Ask::Enough,
    ];
    let mut wire = Vec::new();
    asks.iter().for_each(|a| a.send(&mut wire).unwrap());
    let mut from = wire.as_slice();
    for a in asks {
        assert_eq!(Ask::receive(&mut from).unwrap(), Some(a));
    }
    assert_eq!(Ask::receive(&mut from).unwrap(), None);

    let replies = [
        Reply::Ready,
        Reply::Pages(2),
        Reply::Text("Số lô 42".into()),
        Reply::Text(String::new()),
        Reply::Bad,
        Reply::End,
        Reply::Empty,
    ];
    let mut wire = Vec::new();
    replies.iter().for_each(|r| r.send(&mut wire).unwrap());
    let mut from = wire.as_slice();
    for r in replies {
        assert_eq!(Reply::receive(&mut from).unwrap(), Some(r));
    }
}

#[test]
fn damaged_messages_are_refused() {
    for bytes in [&[9, 0, 0, 0, 0][..], &[3, 1, 0, 0, 0, 0xFF], &[3, 255, 255, 255, 255], &[2, 1, 0, 0, 0, 1], &[3, 9]]
    {
        assert!(Reply::receive(&mut &*bytes).is_err(), "{bytes:?}");
    }
    assert!(Ask::receive(&mut &[1, 2, 0, 0, 0, 1, 1][..]).is_err());
}
