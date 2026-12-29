//! Nhập các ô đang ghim ở menu Start của Windows. File mẫu theo đúng dạng `Export-StartLayout` ghi ra.

use qc_ui::apps::App;
use qc_ui::history::Item;
use qc_ui::pins::Pins;
use qc_ui::start_layout::{Imported, import};

const SAMPLE: &str = r#"<LayoutModificationTemplate xmlns:defaultlayout="http://schemas.microsoft.com/Start/2014/FullDefaultLayout" xmlns:start="http://schemas.microsoft.com/Start/2014/StartLayout" Version="1" xmlns="http://schemas.microsoft.com/Start/2014/LayoutModification">
  <LayoutOptions StartTileGroupCellWidth="6" />
  <DefaultLayoutOverride>
    <StartLayoutCollection>
      <defaultlayout:StartLayout GroupCellWidth="6">
        <start:Group Name="Kho &amp; b&#227;i">
          <start:DesktopApplicationTile Size="2x2" Column="2" Row="2" DesktopApplicationID="Chrome" />
          <start:DesktopApplicationTile Size="2x2" Column="0" Row="0" DesktopApplicationID="microsoft.office.EXCEL.EXE.15" />
          <start:Tile Size="2x2" Column="2" Row="0" AppUserModelID="Microsoft.WindowsCalculator_8wekyb3d8bbwe!App" />
          <start:Folder Name="a > b" Size="2x2" Column="4" Row="0">
            <start:Tile Size="2x2" Column="0" Row="0" AppUserModelID="Zalo" />
            <start:DesktopApplicationTile Size="2x2" Column="2" Row="0" DesktopApplicationID="{6D809377}\7-Zip\7zFM.exe" />
          </start:Folder>
          <start:SecondaryTile AppUserModelID="Microsoft.MicrosoftEdge!App" TileID="1" Arguments="https://a.vn/?x=1&amp;y=2" Size="2x2" Column="0" Row="4" />
        </start:Group>
        <!-- <start:Group Name="Bỏ"> -->
        <start:Group Name="">
          <start:Tile Size="2x2" Column="0" Row="0" AppUserModelID="King.CandyCrush!App" />
          <start:Tile Size='2x2' Column='2' Row='0' AppUserModelID='Notepad' />
        </start:Group>
        <start:Group Name="Trống" />
      </defaultlayout:StartLayout>
    </StartLayoutCollection>
  </DefaultLayoutOverride>
</LayoutModificationTemplate>"#;

fn apps() -> Vec<App> {
    [
        ("Excel", "Microsoft.Office.EXCEL.EXE.15"),
        ("Máy tính", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
        ("Chrome", "Chrome"),
        ("Zalo", "Zalo"),
        ("7-Zip", r"{6D809377}\7-Zip\7zFM.exe"),
        ("Notepad", "Notepad"),
    ]
    .map(|(name, id)| App::new(name.into(), format!(r"shell:AppsFolder\{id}").into()))
    .into()
}

fn shown(pins: &Pins) -> Vec<(String, Vec<String>)> {
    pins.groups.iter().map(|g| (g.name.clone(), g.pins.iter().map(|p| p.name.clone()).collect())).collect()
}

#[test]
fn tiles_come_in_the_order_of_the_screen() {
    let mut pins = Pins::default();
    assert_eq!(import(SAMPLE.as_bytes(), &apps(), &mut pins), Some(Imported { added: 6, skipped: 2 }));
    let want = [("Kho & bãi", vec!["Excel", "Máy tính", "Zalo", "7-Zip", "Chrome"]), ("Đã ghim", vec!["Notepad"])];
    assert_eq!(shown(&pins), want.map(|(g, p)| (g.to_owned(), p.into_iter().map(str::to_owned).collect())));
    // Đường dẫn lấy từ danh sách ứng dụng, để khớp khi kiểm tra ứng dụng còn trong máy không.
    assert_eq!(pins.all().next().unwrap().item.path, br"shell:AppsFolder\Microsoft.Office.EXCEL.EXE.15");
    assert_eq!(Pins::parse(&pins.encode()).unwrap(), pins);
}

#[test]
fn what_is_already_pinned_stays_where_it_is() {
    let mut pins = Pins::default();
    let mine = pins.group("Của tôi");
    let item = Item { path: br"shell:AppsFolder\Chrome".into(), app: Some("Chrome".into()), is_dir: false };
    pins.add(mine, item);
    assert_eq!(import(SAMPLE.as_bytes(), &apps(), &mut pins).unwrap().added, 5);
    assert_eq!(shown(&pins)[0], ("Của tôi".into(), vec!["Chrome".into()]));
    let before = pins.clone();
    assert_eq!(import(SAMPLE.as_bytes(), &apps(), &mut pins).unwrap().added, 0);
    assert_eq!(pins, before, "nhập lần nữa thì không đổi gì");
}

#[test]
fn other_encodings_are_read() {
    let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(SAMPLE.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let with_mark = [&[0xEF, 0xBB, 0xBF], SAMPLE.as_bytes()].concat();
    for file in [utf16, with_mark] {
        let mut pins = Pins::default();
        assert_eq!(import(&file, &apps(), &mut pins).unwrap().added, 6);
        assert_eq!(pins.groups[0].name, "Kho & bãi");
    }
}

#[test]
fn strange_files_are_refused_and_never_crash() {
    for file in ["", "không phải XML", r#"{"pinnedList":[{"packagedAppId":"a"}]}"#, "<html><Tile/></html>"] {
        let mut pins = Pins::default();
        assert_eq!(import(file.as_bytes(), &apps(), &mut pins), None, "{file}");
        assert!(pins.groups.is_empty());
    }
    for end in 0..SAMPLE.len() {
        _ = import(&SAMPLE.as_bytes()[..end], &apps(), &mut Pins::default());
    }
}
