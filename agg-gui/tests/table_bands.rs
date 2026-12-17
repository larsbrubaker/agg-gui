//! The table can stripe unused space without adding selectable or scrollable rows.
use agg_gui::{
    App, Color, Framebuffer, GfxCtx, Modifiers, MouseButton, Size, Table, TableColumn, TableRows,
};
use std::{cell::Cell, rc::Rc, sync::Arc};

#[test]
fn decorative_bands_follow_real_rows_without_producing_cells_or_clicks() {
    agg_gui::ui_thread::mark_current_thread_as_ui_thread_with_own_queue();
    let clicks = Rc::new(Cell::new(None));
    let click = clicks.clone();
    let offset = Rc::new(Cell::new(60.));
    let table = Table::builder()
        .columns(vec![TableColumn::remainder(), TableColumn::remainder()])
        .header_height(20.)
        .row_bands([Color::rgb(1., 0., 0.), Color::rgb(0., 1., 0.)], 8., true)
        .sense_click(true)
        .scroll_offset_cell(offset.clone())
        .rows(TableRows::Homogeneous {
            count: 1,
            height: 24.,
        })
        .cell_painter(Box::new(|cell, _| assert_eq!(cell.row, 0)))
        .on_row_click(Box::new(move |row, col| click.set(Some((row, col)))))
        .build(Arc::new(agg_gui::fonts::standard_ui_font()));
    let rows = table.rows_handle();
    let mut app = App::new(Box::new(table));
    for count in [1, 0] {
        *rows.borrow_mut() = TableRows::Homogeneous { count, height: 24. };
        app.layout(Size::new(160., 108.));
        let mut fb = Framebuffer::new(160, 108);
        app.paint(&mut GfxCtx::new(&mut fb));
        let data = fb.pixels_flipped();
        let pixel = |x: usize, y: usize| &data[(y * 160 + x) * 4..(y * 160 + x) * 4 + 3];
        assert_eq!(pixel(40, 32), [255, 0, 0]);
        assert_eq!(pixel(40, 56), [0, 255, 0]);
        assert_eq!(pixel(40, 80), [255, 0, 0]);
        assert_eq!(pixel(40, 103), [0, 255, 0]);
        assert_ne!(pixel(0, 45), pixel(40, 56));
        assert_ne!(pixel(0, 21), pixel(40, 32));
        assert_eq!(pixel(80, 32), pixel(40, 32));
        assert_eq!(offset.get(), 0.);
        for y in [56., 32.] {
            clicks.set(None);
            app.on_mouse_move(40., y);
            app.on_mouse_down(40., y, MouseButton::Left, Modifiers::default());
            app.on_mouse_up(40., y, MouseButton::Left, Modifiers::default());
            assert_eq!(clicks.get(), (count == 1 && y == 32.).then_some((0, 0)));
        }
    }
}
