//! A folder on disk that is missing shows its message with Try Again (its listing failed as
//! `ListingFailure::Other`), through agg-gui's `App` with real pointer events: pressed while the
//! folder is still away it says the same, and once the folder is back Try Again lists it.

use std::rc::Rc;
use std::sync::Arc;

use agg_gui::text::Font;
use agg_gui::{App, Modifiers, MouseButton, Point, Rect, Size, Widget};
use agg_gui_file_browser::{BrowserConfig, BrowserList, BrowserState, ViewMode};
use agg_gui_files::disk::{AllFiles, DiskFolder};

const WIDTH: f64 = 400.0;
const HEIGHT: f64 = 300.0;
const MESSAGE: &str = "Library Folder Message";
const TRY_AGAIN: &str = "Library Folder Try Again Button";

fn font() -> Arc<Font> {
    Arc::new(Font::from_slice(agg_gui::fonts::NOTO_SANS_REGULAR).expect("bundled font loads"))
}

/// The rectangle of the widget named `id` in the root's coordinates (Y up).
fn find(widget: &dyn Widget, id: &str, origin: Point) -> Option<Rect> {
    let b = widget.bounds();
    let here = Point::new(origin.x + b.x, origin.y + b.y);
    if widget.id() == Some(id) {
        return Some(Rect::new(here.x, here.y, b.width, b.height));
    }
    widget
        .children()
        .iter()
        .find_map(|child| find(child.as_ref(), id, here))
}

fn press_try_again(app: &mut App) {
    let r = find(app.root(), TRY_AGAIN, Point::new(0.0, 0.0)).expect("Try Again");
    let (x, y) = (r.x + r.width / 2.0, HEIGHT - (r.y + r.height / 2.0));
    app.on_mouse_move(x, y);
    app.on_mouse_down_clicks(x, y, MouseButton::Left, Modifiers::default(), 1);
    app.on_mouse_up(x, y, MouseButton::Left, Modifiers::default());
    app.layout(Size::new(WIDTH, HEIGHT));
}

#[test]
fn try_again_lists_a_missing_folder_on_disk_once_it_is_back() {
    let dir = std::env::temp_dir().join(format!(
        "agg-gui-file-browser-try-again-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let folder = dir.join("Brackets");
    agg_gui::set_device_scale(1.0);
    let state = BrowserState::new(
        Box::new(DiskFolder::new(&folder, Rc::new(AllFiles))),
        BrowserConfig::default(),
    );
    state.borrow_mut().set_view_mode(ViewMode::Rows);
    let mut app = App::new(Box::new(BrowserList::new(&state, font())));
    app.layout(Size::new(WIDTH, HEIGHT));
    for _ in 0..2 {
        assert!(find(app.root(), MESSAGE, Point::new(0.0, 0.0)).is_some());
        press_try_again(&mut app);
    }
    std::fs::create_dir_all(&folder).expect("the folder is back");
    std::fs::write(folder.join("Arm.stl"), b"solid arm").expect("its design");
    press_try_again(&mut app);
    assert!(
        find(app.root(), MESSAGE, Point::new(0.0, 0.0)).is_none(),
        "the message is gone"
    );
    assert!(find(app.root(), "Row Item Arm.stl", Point::new(0.0, 0.0)).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
