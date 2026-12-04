//! Multiline text fields with a context menu: copy, cut, paste, select all.
//!
//! egui's text fields have no context menu, and a right click moves the caret
//! (losing the selection). Here the selection survives the right click, and the
//! menu acts on it.

use egui::{
    Id, Response, TextBuffer as _, TextEdit, Ui,
    text::{CCursor, CCursorRange},
    text_edit::TextEditState,
};

use crate::i18n::{I18n, K};

/// What the menu asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Copy,
    Cut,
    Paste,
    SelectAll,
}

/// Shows a multiline field for `text` (read-only unless `editable`) with the
/// context menu; `configure` sets its looks. Returns its response and whether
/// the menu changed the text.
pub(crate) fn text_edit_with_menu(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    editable: bool,
    i18n: &I18n,
    configure: impl for<'t> FnOnce(TextEdit<'t>) -> TextEdit<'t>,
) -> (Response, bool) {
    let ctx = ui.ctx().clone();
    let right_press = ui.input(|i| i.pointer.secondary_pressed());
    let before = TextEditState::load(&ctx, id);
    let response = if editable {
        configure(TextEdit::multiline(text).id(id)).show(ui).response.response
    } else {
        configure(TextEdit::multiline(&mut text.as_str()).id(id))
            .show(ui)
            .response
            .response
    };
    if right_press
        && response.contains_pointer()
        && let Some(b) = before
    {
        // Keep the selection the right click would have replaced.
        b.store(&ctx, id);
    }
    let range = TextEditState::load(&ctx, id).and_then(|s| s.cursor.char_range());
    let mut action = None;
    response.context_menu(|ui| {
        ui.set_min_width(160.0);
        let selected = range.is_some_and(|r| !r.is_empty());
        let item = |ui: &mut Ui, enabled: bool, k: K, keys: &str| {
            ui.add_enabled(enabled, egui::Button::new(i18n.t(k)).shortcut_text(keys))
                .clicked()
        };
        if item(ui, selected, K::Copy, "Ctrl+C") {
            action = Some(Menu::Copy);
        }
        if item(ui, selected && editable, K::Cut, "Ctrl+X") {
            action = Some(Menu::Cut);
        }
        if item(ui, editable, K::Paste, "Ctrl+V") {
            action = Some(Menu::Paste);
        }
        ui.separator();
        if item(ui, true, K::SelectAll, "Ctrl+A") {
            action = Some(Menu::SelectAll);
        }
    });
    let Some(action) = action else { return (response, false) };

    let all = CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()));
    let range = range.unwrap_or(CCursorRange::one(CCursor::new(text.chars().count())));
    let mut state = TextEditState::load(&ctx, id).unwrap_or_default();
    let mut changed = false;
    match action {
        Menu::Copy => ctx.copy_text(range.slice_str(text).to_owned()),
        Menu::SelectAll => state.cursor.set_char_range(Some(all)),
        Menu::Cut | Menu::Paste => {
            if action == Menu::Cut {
                ctx.copy_text(range.slice_str(text).to_owned());
            }
            let clip = (action == Menu::Paste)
                .then(|| arboard::Clipboard::new().ok()?.get_text().ok())
                .flatten();
            if action == Menu::Cut || clip.is_some() {
                let mut cursor = text.delete_selected(&range);
                if let Some(clip) = clip {
                    text.insert_text_at(&mut cursor, &clip, usize::MAX);
                }
                state.cursor.set_char_range(Some(CCursorRange::one(cursor)));
                changed = true;
            }
        }
    }
    state.store(&ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    (response, changed)
}
