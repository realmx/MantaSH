//! Session-owned file, editor, history and Linux-system tools.
use super::*;
use crate::{
    files,
    model::{TransferRecord, TransferState},
};
use gpui_component::IconName;
use gpui_component::menu::ContextMenuExt;

const FILE_PATH_MIN: f32 = 80.;
/// Header geometry and row contents share this list, including the five gaps.
const FILE_ROW_ACTIONS: [(&str, &str, FileAction); 6] = [
    ("preview", "icons/eye.svg", FileAction::Preview),
    ("rename", "icons/pencil.svg", FileAction::Rename),
    ("copy", "icons/copy.svg", FileAction::Copy),
    ("move", "icons/scissors.svg", FileAction::Move),
    ("download", "icons/download.svg", FileAction::Download),
    ("delete", "icons/trash-2.svg", FileAction::Delete),
];

fn can_preview(entry: &FileEntry) -> bool {
    !entry.directory && entry.size.is_none_or(|size| size <= files::EDIT_LIMIT)
}

fn file_action_size(ui: f32) -> f32 {
    (ui + 6.).clamp(20., 26.)
}

fn file_action_width(ui: f32) -> f32 {
    let count = FILE_ROW_ACTIONS.len() as f32;
    file_action_size(ui) * count + theme::SPACE_SMALL * (count - 1.)
}

/// Budget for all six persistent tools plus clear/delete, not just the visible
/// ones. A range growing by one digit must not move a row under the pointer.
fn file_toolbar_width(ui: f32, max_count: &str, paste: Option<&str>) -> f32 {
    let side = file_action_size(ui);
    let base = FILE_PATH_MIN
        + side * 8.
        + theme::SPACE_CONTROL * 3. // panel insets and count padding
        + theme::SPACE_SMALL * 11. // gaps within and between the groups
        + 1. // divider
        + estimate_text_width(max_count, ui);
    base + paste.map_or(0., |label| {
        // Paste icon, full localized label, cancel button and group spacing.
        estimate_text_width(label, ui)
            + side * 2.
            + theme::SPACE_SECTION * 2.
            + theme::SPACE_CONTROL
    })
}

/// Popup actions are deferred. Share a single snapshot across all menu entries,
/// including selection, directory and the exact clipboard generation.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = mantash, no_json)]
pub(super) struct FileMenuAction {
    target: std::sync::Arc<FileSnapshot>,
    clipboard: Option<Id>,
    command: FileCommand,
}

#[derive(Clone, Copy, PartialEq)]
enum FileCommand {
    Preview,
    Edit,
    Download,
    Copy,
    Move,
    Paste,
    CancelClipboard,
    Rename,
    Delete,
    Mkdir,
}

impl FileTool {
    /// Rebuild the flat visible-row index used by the virtualized directory tree.
    /// Only expansion and directory responses call this; scrolling reuses the
    /// snapshot and therefore never walks or lays out the entire tree.
    pub(super) fn rebuild_tree_rows(&mut self, ui_size: f32) {
        fn visit(
            path: &str,
            depth: usize,
            children: &std::collections::HashMap<String, Vec<(String, bool)>>,
            expanded: &std::collections::HashSet<String>,
            rows: &mut Vec<(String, usize)>,
            max_width: &mut f32,
            ui_size: f32,
            show_hidden: bool,
        ) {
            rows.push((path.to_string(), depth));
            let name = path.rsplit('/').next().unwrap_or(path);
            let name = if name.is_empty() { "/" } else { name };
            // Exact row anatomy: indent + chevron slot (ui+2) + 4px gap +
            // folder icon (ui) + 4px gap + label + 4px trailing padding.
            // Combining separate maxima (deepest indent × widest name)
            // overestimated and showed a phantom horizontal scrollbar.
            *max_width = (*max_width).max(
                depth as f32 * 14.
                    + theme::SPACE_SMALL
                    + (ui_size + 2.)
                    + theme::SPACE_SMALL
                    + ui_size
                    + theme::SPACE_SMALL
                    + estimate_text_width(name, ui_size)
                    + theme::SPACE_SMALL,
            );
            if !expanded.contains(path) {
                return;
            }
            let Some(entries) = children.get(path) else {
                return;
            };
            for (name, _) in entries {
                // Hidden directories stay out of the tree unless "show
                // hidden" is on; cached entries just don't render.
                if name.starts_with('.') && !show_hidden {
                    continue;
                }
                let child = if path == "/" {
                    format!("/{name}")
                } else {
                    format!("{path}/{name}")
                };
                visit(
                    &child,
                    depth + 1,
                    children,
                    expanded,
                    rows,
                    max_width,
                    ui_size,
                    show_hidden,
                );
            }
        }

        let mut rows = Vec::new();
        let mut max_width = 0.;
        visit(
            "/",
            0,
            &self.tree_children,
            &self.tree_expanded,
            &mut rows,
            &mut max_width,
            ui_size,
            self.show_hidden,
        );
        self.tree_rows = std::rc::Rc::new(rows);
        self.tree_content_w = max_width;
    }
    /// Rendering, keyboard navigation and action counts must use the same filter.
    fn visible_entries(&self) -> impl Iterator<Item = &FileEntry> {
        self.entries
            .iter()
            .filter(|entry| self.show_hidden || !entry.name.starts_with('.'))
    }
    fn selected_entries(&self) -> impl Iterator<Item = &FileEntry> {
        self.visible_entries()
            .filter(|entry| self.selected.contains(&entry.path))
    }
    /// Range selection and select-all always follow the displayed, filtered order.
    fn visible_paths(&self) -> Vec<String> {
        self.visible_entries()
            .map(|entry| entry.path.clone())
            .collect()
    }
    /// Batch targets keep display order and cannot include a hidden or removed row.
    fn selected_paths(&self) -> Vec<String> {
        self.selected_entries()
            .map(|entry| entry.path.clone())
            .collect()
    }
    /// Editing is offered only for files: exactly one selected entry and it
    /// must not be a directory. Resolved fresh at click time like the other
    /// menu handlers so a stale menu cannot edit a changed selection.
    pub(super) fn edit_target(&self) -> Option<String> {
        let mut selected = self.selected_entries();
        let entry = selected.next()?;
        (!entry.directory && selected.next().is_none()).then(|| entry.path.clone())
    }
}

impl Pane {
    /// While navigating, the previous rows remain painted but are not live targets.
    fn file_listing_ready(&self) -> bool {
        self.state == ConnectionState::Connected
            && self.files.loaded
            && !self.files.loading
            && self.files.request.is_some()
    }
}

/// Rough glyph-width estimate: CJK ~1em, ASCII ~0.6em, plus a little padding.
pub(super) fn estimate_text_width(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { size * 0.6 } else { size })
        .sum::<f32>()
        + size * 0.5
}

impl Workbench {
    /// Navigation can recover a failed load, but must not act on a detached
    /// panel, a replaced listing, or behind a modal / terminal-only view.
    fn file_panel(&self, owner: Owner, request: Option<Id>) -> Option<&Pane> {
        if self.modal.is_some() || self.terminal_only() {
            return None;
        }
        self.active_pane().filter(|pane| {
            pane.owner == owner
                && (pane.files_open || pane.tool == Some(Tool::Files))
                && pane.state == ConnectionState::Connected
                && pane.files.request == request
        })
    }
    /// Selection and focus also require a successfully loaded, idle listing.
    fn live_file_list(&mut self, owner: Owner, request: Option<Id>) -> Option<&mut FileTool> {
        self.file_panel(owner, request)
            .filter(|pane| pane.file_listing_ready())?;
        Some(&mut self.active_pane_mut()?.files)
    }
    /// Read the selection after the row has handled the right click, then freeze it.
    fn file_context_menu(
        &self,
        menu: gpui_component::menu::PopupMenu,
        owner: Owner,
        listing_request: Option<Id>,
    ) -> gpui_component::menu::PopupMenu {
        let Some(pane) = self.file_panel(owner, listing_request) else {
            return menu;
        };
        let target = std::sync::Arc::new(FileSnapshot::capture(pane, pane.files.selected_paths()));
        let buffer = pane.files.clipboard.as_ref().filter(|c| c.owner == owner);
        let clipboard = buffer.map(|c| c.mode);
        let busy = !pane.file_listing_ready();
        let count = target.paths.len();
        let edit = pane.files.edit_target();
        let editable = edit.is_some();
        let previewable = edit.is_some_and(|path| {
            pane.files
                .entries
                .iter()
                .any(|entry| entry.path == path && can_preview(entry))
        });
        let action = |command| {
            Box::new(FileMenuAction {
                command,
                target: target.clone(),
                clipboard: buffer.map(|c| c.id),
            })
        };
        let can_paste = clipboard.is_some();
        // A pending move pastes as "Move here", never as a copy.
        let paste_label = if clipboard == Some(ClipboardMode::Move) {
            self.t("move_here")
        } else {
            self.t("paste")
        };
        let cancel_label = if clipboard == Some(ClipboardMode::Move) {
            self.t("cancel_move")
        } else {
            self.t("cancel_copy")
        };
        let no_targets = count == 0;
        let multi = count != 1;
        menu.menu_with_disabled(
            self.t("preview").to_string(),
            action(FileCommand::Preview),
            !previewable || busy,
        )
        .menu_with_disabled(
            self.t("edit").to_string(),
            action(FileCommand::Edit),
            !editable || busy,
        )
        .menu_with_disabled(
            self.t("download").to_string(),
            action(FileCommand::Download),
            no_targets || busy,
        )
        .menu_with_disabled(
            self.t("copy").to_string(),
            action(FileCommand::Copy),
            no_targets || busy,
        )
        .menu_with_disabled(
            self.t("move").to_string(),
            action(FileCommand::Move),
            no_targets || busy,
        )
        .menu_with_disabled(
            paste_label.to_string(),
            action(FileCommand::Paste),
            !can_paste || busy,
        )
        .when(can_paste, |menu| {
            menu.menu(
                cancel_label.to_string(),
                action(FileCommand::CancelClipboard),
            )
        })
        // Destructive actions follow the safe file
        // operations; refresh remains in the toolbar.
        .menu_with_disabled(
            self.t("mkdir").to_string(),
            action(FileCommand::Mkdir),
            busy,
        )
        .separator()
        .menu_with_disabled(
            self.t("rename").to_string(),
            action(FileCommand::Rename),
            multi || no_targets || busy,
        )
        .menu_element_with_disabled(action(FileCommand::Delete), no_targets || busy, {
            let label = self.t("delete").to_string();
            let color = theme::Palette::new(self.prefs.effective_theme());
            move |_, _| {
                div()
                    .text_color(if no_targets || busy {
                        color.muted
                    } else {
                        color.buttons.danger.ink
                    })
                    .child(label.clone())
            }
        })
    }

    /// Never retarget an open context menu to newly selected files, a different
    /// directory, a hidden panel or a clipboard replaced while the menu was open.
    pub(super) fn perform_file_menu(
        &mut self,
        action: &FileMenuAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = action.target.owner;
        let Some(pane) = self
            .file_panel(owner, action.target.listing)
            .filter(|pane| pane.file_listing_ready())
        else {
            return;
        };
        if FileSnapshot::capture(pane, pane.files.selected_paths()) != *action.target
            || pane.files.clipboard.as_ref().map(|c| c.id) != action.clipboard
        {
            return;
        }
        match action.command {
            FileCommand::Preview | FileCommand::Edit => {
                if let Some(path) = pane.files.edit_target() {
                    let intent = if action.command == FileCommand::Preview {
                        OpenIntent::Preview
                    } else {
                        OpenIntent::Edit
                    };
                    self.open_document(owner, path, intent, window, cx);
                }
            }
            FileCommand::Download => self.choose_transfer(owner, false, true, window, cx),
            FileCommand::Copy => self.mark_file_selection(owner, ClipboardMode::Copy, cx),
            FileCommand::Move => self.mark_file_selection(owner, ClipboardMode::Move, cx),
            FileCommand::Paste => self.paste_file_clipboard(owner, cx),
            FileCommand::CancelClipboard => self.cancel_file_clipboard(owner, cx),
            FileCommand::Rename => self.file_name_form(owner, true, window, cx),
            FileCommand::Delete => self.review_file_delete(owner, window, cx),
            FileCommand::Mkdir => self.file_name_form(owner, false, window, cx),
        }
    }

    /// Escape, blank space and the count control all restore keyboard navigation.
    pub(super) fn clear_file_selection(
        &mut self,
        owner: Owner,
        request: Option<Id>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(list) = self.live_file_list(owner, request) {
            list.selected.clear();
            list.focus.focus(window);
            cx.notify();
        }
    }
    /// Reject clicks from a replaced listing or another pane before changing selection or opening.
    pub(super) fn file_row_action(
        &mut self,
        owner: Owner,
        request: Option<Id>,
        path: &str,
        range: bool,
        additive: bool,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = self.live_file_list(owner, request) else {
            return;
        };
        let visible = list.visible_paths();
        if !list.selected.click(&visible, path, range, additive) {
            return;
        }
        list.focus.focus(window);
        if open && !range && !additive {
            let directory = list
                .entries
                .iter()
                .any(|entry| entry.path == path && entry.directory);
            if directory {
                self.navigate(owner, Some(path.to_owned()), cx);
            } else {
                self.open_document(
                    owner,
                    path.to_owned(),
                    crate::files::OpenIntent::Auto,
                    window,
                    cx,
                );
            }
        }
        cx.notify();
    }
    fn select_all_files(&mut self, owner: Owner, request: Option<Id>, cx: &mut Context<Self>) {
        if let Some(list) = self.live_file_list(owner, request) {
            let visible = list.visible_paths();
            list.selected.select_all(&visible);
            cx.notify();
        }
    }
    /// Cycle a header's order (descending, ascending, default) and reorder rows in place.
    ///
    /// Selection is keyed by path, so selected rows stay selected; later Shift ranges and
    /// arrow keys read `visible_paths()`, which now follows the displayed order.
    pub(super) fn toggle_file_sort(
        &mut self,
        owner: Owner,
        column: crate::files::SortColumn,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.pane_mut(owner) {
            pane.files.sort = pane.files.sort.toggled(column);
            crate::files::sort_entries(&mut pane.files.entries, pane.files.sort);
            cx.notify();
        }
    }
    /// Hiding files must also remove their batch targets and any hidden range pivot.
    pub(super) fn toggle_hidden_files(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let ui = self.prefs.ui_size;
        if let Some(pane) = self.pane_mut(owner) {
            pane.files.show_hidden = !pane.files.show_hidden;
            let visible = pane.files.visible_paths();
            pane.files.selected.retain_visible(&visible);
            // The tree rows filter hidden directories by the same flag, so
            // they must be rebuilt for the toggle to take effect immediately.
            pane.files.rebuild_tree_rows(ui);
            cx.notify();
        }
    }
    /// Freeze the current visible selection before showing a destructive-operation confirmation.
    pub(super) fn review_file_delete(
        &mut self,
        owner: Owner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.active_pane().filter(|pane| {
            self.file_panel(owner, pane.files.request).is_some() && pane.file_listing_ready()
        }) else {
            return;
        };
        let paths = pane.files.selected_paths();
        if !paths.is_empty() {
            let origin = FileSnapshot::capture(pane, paths.clone());
            self.show_modal(
                Modal::DeleteFiles {
                    owner,
                    paths,
                    origin,
                },
                window,
                cx,
            );
        }
    }
    pub(super) fn navigate(&mut self, owner: Owner, path: Option<String>, cx: &mut Context<Self>) {
        let Some(pane) = self.pane_mut(owner) else {
            return;
        };
        if !matches!(pane.spec, SessionSpec::Ssh { .. }) {
            return;
        }
        let path = path.unwrap_or_else(|| pane.files.path.clone());
        let request = Id::new_v4();
        pane.files.request = Some(request);
        pane.files.loading = true;
        pane.files.error = None;
        pane.files.link_target = None;
        self.backend.list_files(owner, request, path);
        cx.notify();
    }
    pub(super) fn open_document(
        &mut self,
        owner: Owner,
        path: String,
        intent: crate::files::OpenIntent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.file_path_busy(owner, &path) {
            return;
        }
        // A clean document left by an earlier attempt is never reused: drop
        // it so the fresh read below goes through the current attempt.
        if let Some(pane) = self.pane_mut(owner) {
            let stale: Vec<Id> = pane
                .documents
                .iter()
                .filter(|doc| {
                    doc.original.path == path
                        && Self::binding_of(pane, doc) == editor::DocumentBinding::StaleClean
                })
                .map(|doc| doc.id)
                .collect();
            if !stale.is_empty() {
                pane.documents.retain(|doc| !stale.contains(&doc.id));
                if pane.active_document.is_some_and(|id| stale.contains(&id)) {
                    pane.active_document = pane.documents.last().map(|doc| doc.id);
                }
            }
        }
        // A dirty edit draft always wins: never open a conflicting remote
        // preview. An earlier attempt's draft is shown as-is; the editor
        // offers to continue it on the current connection when safe.
        if let Some(id) = self.pane(owner).and_then(|pane| {
            pane.documents
                .iter()
                .find(|doc| {
                    doc.original.path == path && (doc.dirty || doc.saving || doc.owner != owner)
                })
                .map(|doc| doc.id)
        }) {
            if let Some(pane) = self.pane_mut(owner) {
                pane.active_document = Some(id);
                if let Some(document) = pane.documents.iter_mut().find(|document| document.id == id)
                {
                    // Promote an accidental preview flag off when the draft is dirty/editable.
                    if document.dirty || document.saving {
                        document.preview = false;
                    }
                }
            }
            self.show_modal(Modal::Editor { owner }, window, cx);
            return;
        }
        // Reopening an existing path always starts a fresh remote read. The
        // document entity is reused only after the newest response arrives,
        // so the editor cannot display stale input from an older open.
        let (existing_id, encoding) = {
            let Some(pane) = self.pane(owner) else {
                return;
            };
            let existing_id = pane
                .documents
                .iter()
                .find(|document| document.owner == owner && document.original.path == path)
                .map(|document| document.id);
            let encoding = existing_id
                .and_then(|id| pane.documents.iter().find(|document| document.id == id))
                .map(|document| document.encoding)
                .or(pane.files.encoding);
            (existing_id, encoding)
        };
        let request = Id::new_v4();
        if let Some(pane) = self.pane_mut(owner) {
            pane.opened_requests
                .insert(request, (path.clone(), existing_id, intent));
            pane.open_latest.insert(path.clone(), request);
            if let Some(id) = existing_id {
                if let Some(document) = pane.documents.iter_mut().find(|document| document.id == id)
                {
                    document.open_request = Some(request);
                }
                pane.active_document = Some(id);
            }
        }
        self.backend
            .open_file(owner, request, path, encoding, intent);
        if existing_id.is_some() {
            self.show_modal(Modal::Editor { owner }, window, cx);
            if let Some(document) = self.pane(owner).and_then(|pane| {
                pane.active_document
                    .and_then(|id| pane.documents.iter().find(|document| document.id == id))
            }) {
                document.input.focus_handle(cx).focus(window);
            }
        }
        cx.notify();
    }
    pub(super) fn add_document(
        &mut self,
        owner: Owner,
        file: OpenedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = Id::new_v4();
        let encoding = file.encoding;
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx)
                .code_editor("plain_text")
                .line_number(true)
                .searchable(true)
                .soft_wrap(false);
            state.set_value(file.text.clone(), window, cx);
            state
        });
        self.subscriptions.push(
            cx.subscribe(&input, move |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    // Look up by ID only: an explicit continue may rebind the
                    // draft to a newer attempt after this subscription exists.
                    if let Some(doc) = this.document_by_id_mut(id) {
                        if doc.reverting {
                            // The Change arrives deferred after a close-with-
                            // discard rewrote the buffer; it restores the
                            // original text and must not re-dirty the draft.
                            doc.reverting = false;
                        } else {
                            doc.revision += 1;
                            doc.dirty = doc.encoding != doc.original.encoding
                                || doc.input.read(cx).value().as_ref() != doc.original.text;
                        }
                    }
                    cx.notify();
                }
            }),
        );
        if let Some(pane) = self.pane_mut(owner) {
            let preview = file.read_only;
            let endpoint = editor::DocumentEndpoint::of(&pane.spec);
            pane.documents.push(Document {
                owner,
                endpoint,
                id,
                original: file,
                input,
                encoding,
                revision: 0,
                dirty: false,
                preview,
                open_request: None,
                reverting: false,
                saving: false,
                save_snapshot: None,
                formatting: None,
                error: None,
            });
            pane.active_document = Some(id);
        }
        // A background read may populate its session, but cannot take over another view.
        if self.active_owner() == Some(owner)
            && (self.modal.is_none()
                || matches!(self.modal, Some(Modal::Editor { owner: current }) if current == owner))
        {
            self.show_modal(Modal::Editor { owner }, window, cx);
            if let Some(doc) = self.document(owner, id) {
                doc.input.focus_handle(cx).focus(window);
            }
        }
    }
    /// Replace an existing document with the newest successful remote read.
    /// The request id prevents an older reopen response from restoring stale
    /// text after a newer read has already been started.
    pub(super) fn refresh_document(
        &mut self,
        owner: Owner,
        id: Id,
        request: Id,
        file: OpenedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(document) = self.document_mut(owner, id) else {
            return false;
        };
        if document.open_request != Some(request) {
            return false;
        }
        if document.dirty || document.saving {
            document.open_request = None;
            return true;
        }
        let input = document.input.clone();
        document.open_request = None;
        document.preview = file.read_only;
        document.original = file.clone();
        document.encoding = file.encoding;
        document.revision = document.revision.wrapping_add(1);
        document.dirty = false;
        document.reverting = true;
        document.saving = false;
        document.save_snapshot = None;
        document.formatting = None;
        document.error = None;
        if let Some(pane) = self.pane_mut(owner) {
            pane.active_document = Some(id);
        }
        input.update(cx, |state, cx| state.set_value(file.text, window, cx));
        if matches!(self.modal, Some(Modal::Editor { owner: modal_owner }) if modal_owner == owner)
        {
            input.focus_handle(cx).focus(window);
        }
        cx.notify();
        true
    }

    /// Read-only view of one document, mirroring [`Self::document_mut`].
    fn document(&self, owner: Owner, id: Id) -> Option<&Document> {
        self.tabs
            .iter()
            .flat_map(|t| &t.panes)
            .find(|p| p.owner == owner)
            .and_then(|p| p.documents.iter().find(|d| d.id == id && d.owner == owner))
    }
    pub(super) fn save_document(
        &mut self,
        owner: Owner,
        id: Id,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        if !self
            .pane(owner)
            .is_some_and(|pane| pane.state == ConnectionState::Connected)
        {
            return;
        }
        if self
            .document(owner, id)
            .is_some_and(|doc| self.file_path_busy(owner, &doc.original.path))
        {
            return;
        }
        let Some(doc) = self.document_mut(owner, id) else {
            return;
        };
        if doc.preview || doc.original.lossy || doc.saving || (!doc.dirty && !force) {
            return;
        }
        doc.saving = true;
        doc.error = None;
        let original = doc.original.clone();
        let text = doc.input.read(cx).value().to_string();
        let encoding = doc.encoding;
        let revision = doc.revision;
        doc.save_snapshot = Some((revision, text.clone(), encoding));
        self.backend
            .save_file(owner, id, revision, original, text, encoding, force);
        cx.notify();
    }
    pub(super) fn reload_document(&mut self, owner: Owner, id: Id, cx: &mut Context<Self>) {
        let Some(doc) = self.document_mut(owner, id) else {
            return;
        };
        let path = doc.original.path.clone();
        let encoding = doc.encoding;
        let request = Id::new_v4();
        if let Some(document) = self.document_mut(owner, id) {
            document.open_request = Some(request);
        }
        if let Some(pane) = self.pane_mut(owner) {
            // Keep the old draft until the replacement read actually succeeds.
            pane.opened_requests.insert(
                request,
                (path.clone(), Some(id), crate::files::OpenIntent::Edit),
            );
            pane.open_latest.insert(path.clone(), request);
            self.backend.open_file(
                owner,
                request,
                path,
                Some(encoding),
                crate::files::OpenIntent::Edit,
            );
        }
        cx.notify();
    }
    #[cfg(debug_assertions)]
    fn is_port_qa_owner(&self, owner: Owner) -> bool {
        self.qa
            .as_ref()
            .is_some_and(|qa| qa.ports_fixture_owner == Some(owner))
    }
    pub(super) fn refresh_monitor(&mut self, owner: Owner, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if self.is_port_qa_owner(owner) {
            return;
        }
        let Some(pane) = self.pane_mut(owner) else {
            return;
        };
        if pane.monitor_request.is_some()
            || pane.state != ConnectionState::Connected
            || !matches!(pane.spec, SessionSpec::Ssh { .. })
        {
            return;
        }
        let request = Id::new_v4();
        pane.monitor_request = Some(request);
        pane.last_sample = Instant::now();
        let previous = pane.monitor.clone();
        self.backend.sample(owner, request, previous);
        cx.notify();
    }
    pub(super) fn file_name_form(
        &mut self,
        owner: Owner,
        rename: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.pane(owner) else {
            return;
        };
        let paths = if rename {
            pane.files.selected_paths()
        } else {
            Vec::new()
        };
        if rename && paths.len() != 1 {
            return;
        }
        let original = paths.first().cloned();
        let origin = FileSnapshot::capture(pane, paths);
        if !origin.matches(pane) {
            return;
        }
        self.file_name_target(origin, original, window, cx);
    }
    pub(super) fn choose_transfer(
        &mut self,
        owner: Owner,
        upload: bool,
        directories: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.choose_transfer_targets(owner, upload, directories, None, window, cx);
    }
    pub(super) fn choose_transfer_targets(
        &mut self,
        owner: Owner,
        upload: bool,
        directories: bool,
        targets: Option<Vec<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self
            .pane(owner)
            .filter(|pane| pane.state == ConnectionState::Connected)
        else {
            return;
        };
        let SessionSpec::Ssh { profile, .. } = &pane.spec else {
            return;
        };
        let profile = profile.clone();
        let directory = pane.files.path.clone();
        let row_target = targets.is_some();
        let selected = targets.unwrap_or_else(|| pane.files.selected_paths());
        let origin = FileSnapshot::capture(pane, selected.clone());
        if !origin.matches(pane) {
            return;
        }
        if !upload && selected.is_empty() {
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: upload && !directories,
            directories: !upload || directories,
            multiple: upload,
            prompt: Some(self.t(if upload { "upload" } else { "download" }).into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = prompt.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let still_current = this.active_pane().is_some_and(|pane| {
                        origin.matches(pane)
                            && (upload || row_target || pane.files.selected_paths() == selected)
                    });
                    if !still_current {
                        this.notice = Some(this.t("transfer_target_changed").into());
                        cx.notify();
                        return;
                    }
                    let mut records = Vec::new();
                    if upload {
                        for path in paths {
                            let name = path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            match files::join(&directory, &name) {
                                Ok(remote) => records.push(Self::transfer_record(
                                    owner,
                                    profile.clone(),
                                    true,
                                    path.to_string_lossy().into_owned(),
                                    remote,
                                )),
                                Err(error) => this.notice = Some(error.to_string()),
                            }
                        }
                    } else if let Some(local_directory) = paths.first() {
                        for path in &selected {
                            let name = path.rsplit('/').next().unwrap_or("");
                            if let Err(error) = files::valid_download_name(name, cfg!(windows)) {
                                this.notice = Some(error.to_string());
                            } else {
                                records.push(Self::transfer_record(
                                    owner,
                                    profile.clone(),
                                    false,
                                    local_directory.join(name).to_string_lossy().into_owned(),
                                    path.clone(),
                                ));
                            }
                        }
                    }
                    if !records.is_empty() {
                        this.show_transfer_confirmation(owner, records, window, cx);
                    }
                });
            }
        })
        .detach();
    }
    pub(super) fn transfer_record(
        owner: Owner,
        profile: Profile,
        upload: bool,
        local: String,
        remote: String,
    ) -> TransferRecord {
        TransferRecord {
            id: Id::new_v4(),
            profile,
            upload,
            local,
            remote,
            session: Some(owner.session),
            attempt: Some(owner.attempt),
            state: TransferState::Queued,
            bytes: 0,
            total: None,
            error: None,
            timestamp: chrono::Utc::now().timestamp_millis(),
        }
    }
    /// Open immediately, then resolve local upload sizes on the background runtime.
    pub(super) fn show_transfer_confirmation(
        &mut self,
        owner: Owner,
        records: Vec<TransferRecord>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if records.is_empty()
            || !self
                .pane(owner)
                .is_some_and(|pane| pane.state == ConnectionState::Connected)
            || !records.iter().all(|record| record.belongs_to(owner))
        {
            return;
        }
        let batch = Id::new_v4();
        let sources: Vec<(Id, String)> = records
            .iter()
            .filter(|record| record.upload)
            .map(|record| (record.id, record.local.clone()))
            .collect();
        let review_origin = self
            .pane(owner)
            .map(|pane| (pane.files.path.clone(), pane.files.request));
        self.show_modal(
            Modal::Transfer {
                owner,
                batch,
                records,
                overwrite: false,
                review_origin,
                phase: super::dialogs::TransferPhase::Review,
            },
            window,
            cx,
        );
        if sources.is_empty() {
            return;
        }
        let runtime = self.backend.runtime.clone();
        cx.spawn_in(window, async move |this, cx| {
            let sizes = runtime
                .spawn(async move {
                    let mut sizes = Vec::with_capacity(sources.len());
                    for (id, path) in sources {
                        let size = files::upload_file_size(std::path::Path::new(&path)).await;
                        sizes.push((id, size));
                    }
                    sizes
                })
                .await;
            if let Ok(sizes) = sizes {
                let _ = this.update_in(cx, |this, _, cx| {
                    if let Some(Modal::Transfer {
                        owner: current,
                        batch: current_batch,
                        phase: super::dialogs::TransferPhase::Review,
                        records,
                        ..
                    }) = &mut this.modal
                        && *current == owner
                        && *current_batch == batch
                    {
                        for (id, size) in sizes {
                            if let Some(record) = records.iter_mut().find(|record| record.id == id)
                            {
                                record.total = size;
                            }
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    pub(super) fn retry_transfer(
        &mut self,
        record: TransferRecord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = record.session.and_then(|session| self.tabs.iter().flat_map(|t| &t.panes)
            .find(|pane| pane.owner.session == session
                && pane.state == ConnectionState::Connected
                && matches!(&pane.spec, SessionSpec::Ssh { profile, .. } if profile.id == record.profile.id))
            .map(|pane| pane.owner));
        if let Some(owner) = owner {
            let record = Self::transfer_record(
                owner,
                record.profile,
                record.upload,
                record.local,
                record.remote,
            );
            self.show_transfer_confirmation(owner, vec![record], window, cx);
        } else {
            self.notice = Some(format!("{}: {}", self.t("reconnect"), record.profile.name));
            cx.notify();
        }
    }
    /// Submit once, then retain exact record UUIDs until all workers settle.
    pub(super) fn confirm_transfers(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Transfer {
            owner,
            batch,
            records,
            overwrite,
            phase,
            review_origin,
        }) = &self.modal
        else {
            return;
        };
        if *phase != super::dialogs::TransferPhase::Review || records.is_empty() {
            return;
        }
        let owner = *owner;
        let batch = *batch;
        let overwrite = *overwrite;
        let records = records.clone();
        let Some(pane) = self
            .pane(owner)
            .filter(|pane| pane.state == ConnectionState::Connected)
        else {
            self.notice = Some(self.t("transfer_target_changed").into());
            cx.notify();
            return;
        };
        let file_path = pane.files.path.clone();
        let file_request = pane.files.request;
        if !review_origin
            .as_ref()
            .is_some_and(|(path, request)| *path == file_path && *request == file_request)
        {
            self.notice = Some(self.t("transfer_target_changed").into());
            cx.notify();
            return;
        }
        if !records.iter().all(|record| record.belongs_to(owner))
            || self.transfer_batches.contains_key(&batch)
        {
            return;
        }
        if let Some(Modal::Transfer { phase, .. }) = &mut self.modal {
            *phase = super::dialogs::TransferPhase::Running;
        }
        self.transfer_batches.insert(
            batch,
            super::TransferBatch {
                owner,
                ids: records.iter().map(|record| record.id).collect(),
                file_path,
                file_request,
            },
        );
        for record in records {
            self.transfers.push(record.clone());
            self.backend.transfer(owner, record, overwrite);
        }
        cx.notify();
    }
    /// Ask the worker to stop; its terminal reply, not the request, settles the batch.
    pub(super) fn cancel_transfer(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.backend.cancel_transfer(id) {
            cx.notify();
        }
    }
    pub(super) fn render_tool(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        let tool = self.active_tool().unwrap_or(Tool::System);
        let body = match tool {
            Tool::Files => self.render_files(cx),
            // History and editor actions belong to modal instances. Legacy tool
            // identifiers must not render an unowned command-submission surface.
            Tool::System | Tool::Editor | Tool::History => self.render_monitor(window, cx),
        };
        div()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(body)
            .into_any_element()
    }
    pub(super) fn render_files_toolbar(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = theme::Palette::new(self.prefs.effective_theme());
        let Some(pane) = self
            .active_pane()
            .filter(|p| matches!(p.spec, SessionSpec::Ssh { .. }))
        else {
            return div().into_any_element();
        };
        let owner = pane.owner;
        let request = pane.files.request;
        let connected = pane.state == ConnectionState::Connected;
        let ready = pane.file_listing_ready();
        let ui = self.prefs.ui_size;
        let side = file_action_size(ui);
        let width = f32::from(self.body_bounds.size.width).max(240.);
        let icon = |id: &'static str| self.button(id, "").ghost().size(px(side)).px_0();
        let divider = || div().flex_none().w(px(1.)).h(px(ui)).bg(p.border);
        let row = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .flex_shrink_0()
                .w_full()
                .h(px(self.input_height()))
                .gap(px(theme::SPACE_SMALL))
                .overflow_x_scroll()
        };
        let navigation = row("files-navigation")
            .child(
                icon("parent-dir")
                    .disabled(!connected || pane.files.path == "/")
                    .icon(IconName::ChevronUp)
                    .tooltip(self.t("parent"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(p) = this.file_panel(owner, request) {
                            this.navigate(owner, Some(files::parent(&p.files.path)), cx);
                        }
                    })),
            )
            .child({
                // The path input stays mounted and visible whenever the file
                // panel is open; its value is only ever the current directory
                // (Event::Files syncs both directions).
                let host = div()
                    .id("path-host")
                    .flex_1()
                    .min_w(px(FILE_PATH_MIN))
                    .h(px(self.input_height()))
                    .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key.as_str() == "enter"
                            && event.keystroke.modifiers == Modifiers::default()
                        {
                            if let Some(p) = this.file_panel(owner, request) {
                                let input = p.files.input.clone();
                                let target = input.read(cx).value().trim().to_string();
                                if target.is_empty() {
                                    // An empty entry is not a directory:
                                    // keep the input mirroring the current
                                    // path instead of navigating.
                                    let current = p.files.path.clone();
                                    input.update(cx, |s, cx| s.set_value(current, window, cx));
                                } else {
                                    this.navigate(owner, Some(target), cx);
                                }
                            }
                            cx.stop_propagation();
                        }
                    }))
                    .child(
                        self.input_box(&pane.files.input)
                            .w_full()
                            .disabled(!connected),
                    );
                // QA-only measure hook: reports the input host's exact
                // painted bounds so pixel checks target the real box.
                #[cfg(debug_assertions)]
                let host = if self.qa.is_some() {
                    let measure = cx.entity();
                    host.child(
                        canvas(
                            move |bounds, _, cx| {
                                measure.update(cx, |this, _| {
                                    if let Some(qa) = &mut this.qa {
                                        qa.files_input_bounds = Some(bounds);
                                    }
                                });
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                } else {
                    host
                };
                host
            })
            .child({
                // Keep the button in place while loading: only its icon swaps
                // for the spinner, so the toolbar width never shifts.
                let refresh = icon("refresh-files")
                    .svg_icon("icons/refresh-cw.svg")
                    .tooltip(self.t(if pane.files.loading {
                        "loading"
                    } else {
                        "refresh"
                    }))
                    .disabled(!connected || pane.files.loading);
                let refresh = if pane.files.loading {
                    refresh.icon_element(self.loading_spinner())
                } else {
                    refresh
                };
                refresh
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this
                            .file_panel(owner, request)
                            .is_some_and(|p| !p.files.loading)
                        {
                            this.navigate(owner, None, cx);
                        }
                    }))
                    .into_any_element()
            })
            .child(
                icon("hidden-files")
                    .icon(IconName::Eye)
                    .disabled(!connected)
                    .selected(pane.files.show_hidden)
                    .tooltip(self.t("hidden"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.file_panel(owner, request).is_some() {
                            this.toggle_hidden_files(owner, cx);
                        }
                    })),
            );
        let clipboard = pane
            .files
            .clipboard
            .as_ref()
            .filter(|c| c.owner == owner)
            .map(|buffer| {
                let (label, cancel) = if buffer.mode == ClipboardMode::Move {
                    (self.t("move_here"), self.t("cancel_move"))
                } else {
                    (self.t("paste"), self.t("cancel_copy"))
                };
                let count = buffer.sources.len();
                let title = format!("{label} ({count})");
                let tooltip = format!("{label} · {count} {}", self.t("file_items"));
                (buffer.id, title, tooltip, cancel)
            });
        let count_label = format!("{} {}", pane.files.entries.len(), self.t("selected"));
        let one_line = file_toolbar_width(
            ui,
            &count_label,
            clipboard.as_ref().map(|(_, title, ..)| title.as_str()),
        );
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .whitespace_nowrap()
            .gap(px(theme::SPACE_SMALL))
            .child(
                icon("new-directory")
                    .disabled(!ready)
                    .svg_icon("icons/folder-plus.svg")
                    .tooltip(self.t("mkdir"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.live_file_list(owner, request).is_some() {
                            this.file_name_form(owner, false, w, cx);
                        }
                    })),
            )
            .child(
                icon("upload-file")
                    .svg_icon("icons/upload.svg")
                    .primary()
                    .tooltip(self.t("upload"))
                    .disabled(!ready)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.live_file_list(owner, request).is_some() {
                            this.choose_transfer(owner, true, false, w, cx);
                        }
                    })),
            )
            .child(
                icon("transfer-history")
                    .svg_icon("icons/arrow-down-up.svg")
                    .tooltip(self.t("transfer"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if this.file_panel(owner, request).is_some() {
                            this.show_modal(Modal::Transfers { owner }, w, cx);
                        }
                    })),
            )
            .when_some(clipboard, |row, (id, title, tooltip, cancel)| {
                let blocked = !ready
                    || pane.files.pending.values().any(|pending| {
                        matches!(
                            pending.operation,
                            crate::services::FileOperation::Move(..)
                                | crate::services::FileOperation::Copy(..)
                        )
                    });
                row.child(divider())
                    .child(
                        self.button("paste-files", title)
                            .svg_icon("icons/clipboard-paste.svg")
                            .ghost()
                            .primary()
                            .tooltip(tooltip)
                            .disabled(blocked)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.live_file_list(owner, request).is_some_and(|list| {
                                    list.clipboard.as_ref().is_some_and(|c| c.id == id)
                                }) {
                                    this.paste_file_clipboard(owner, cx);
                                }
                            })),
                    )
                    .child(
                        icon("cancel-file-clipboard")
                            .icon(IconName::Close)
                            .tooltip(cancel)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.file_panel(owner, request).is_some_and(|p| {
                                    p.files.clipboard.as_ref().is_some_and(|c| c.id == id)
                                }) {
                                    this.cancel_file_clipboard(owner, cx);
                                }
                            })),
                    )
            });
        let selected = if pane.files.selected.is_empty() || !connected || !pane.files.loaded {
            0
        } else {
            pane.files.selected_entries().count()
        };
        let selection = (selected > 0).then(|| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::SPACE_SMALL))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::SPACE_SMALL))
                        .pl(px(theme::SPACE_CONTROL))
                        .rounded(px(theme::SPACE_SMALL))
                        .bg(p.selected)
                        .whitespace_nowrap()
                        .text_color(if ready { p.accent } else { p.muted })
                        .child(format!("{selected} {}", self.t("selected")))
                        .child(
                            icon("clear-file-selection")
                                .icon(IconName::Close)
                                .disabled(!ready)
                                .tooltip(self.t("clear_selection"))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.clear_file_selection(owner, request, w, cx);
                                })),
                        ),
                )
                .child(
                    icon("delete-file")
                        .svg_icon("icons/trash-2.svg")
                        .danger()
                        .tooltip(self.t("delete"))
                        .disabled(!ready)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.live_file_list(owner, request).is_some() {
                                this.review_file_delete(owner, w, cx);
                            }
                        })),
                )
        });

        // The resize strip supplies the matching top inset. An explicit width
        // feeds the flex path host; a very long translation can scroll intact.
        let toolbar = div()
            .relative()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .w(px(width))
            .bg(p.surface)
            .gap(px(theme::SPACE_SMALL))
            .px(px(theme::SPACE_CONTROL))
            .pb(px(theme::SPACE_SMALL))
            .border_b_1()
            .border_color(p.border);
        let toolbar = if width < one_line {
            toolbar
                .child(navigation.children(selection))
                .child(row("files-operations").child(actions))
        } else {
            toolbar.child(
                navigation
                    .child(divider())
                    .child(actions)
                    .children(selection),
            )
        };
        #[cfg(debug_assertions)]
        let toolbar = toolbar.when(self.qa.is_some(), |d| {
            let measure = cx.entity();
            d.child(
                canvas(
                    move |bounds, _, cx| {
                        measure.update(cx, |this, _| {
                            if let Some(qa) = &mut this.qa {
                                qa.files_toolbar_bounds = Some(bounds);
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
        });
        toolbar.into_any_element()
    }

    /// Buttons always address their own row. An idle download or delete is neutral;
    /// only the hovered glyph signals intent. Native buttons retain keyboard focus.
    fn render_file_row_actions(
        &self,
        pane: &Pane,
        entry: &FileEntry,
        side: f32,
        p: theme::Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let owner = pane.owner;
        let request = pane.files.request;
        let moving = pane.files.clipboard.as_ref().is_some_and(|buffer| {
            buffer.owner == owner
                && buffer.mode == ClipboardMode::Move
                && buffer
                    .sources
                    .iter()
                    .any(|source| source.path == entry.path)
        });
        let mut actions = div().flex().items_center().gap(px(theme::SPACE_SMALL));
        for (key, icon, action) in FILE_ROW_ACTIONS {
            let target = entry.path.clone();
            let marked = moving && matches!(action, FileAction::Move);
            let disabled = !pane.file_listing_ready()
                || (matches!(action, FileAction::Preview) && !can_preview(entry));
            let hover = if matches!(action, FileAction::Delete) {
                p.error
            } else {
                p.accent
            };
            let button = self
                .button(SharedString::from(format!("file-{key}-{target}")), "")
                .ghost()
                .size(px(side))
                .px_0()
                .svg_icon(icon)
                .when(!marked && !disabled, |button| {
                    button.icon_element(
                        gpui::svg()
                            .path(icon)
                            .flex_none()
                            .size(px((self.prefs.ui_size + 2.).min(20.)))
                            .text_color(p.text)
                            .group_hover("file-action", |s| s.text_color(hover)),
                    )
                })
                .selected(marked)
                .disabled(disabled)
                .tooltip(format!("{} · {}", self.t(key), entry.name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if this.live_file_list(owner, request).is_some() {
                        this.file_direct_action(owner, request, target.clone(), action, window, cx);
                    }
                }));
            actions = actions.child(
                div()
                    .group("file-action")
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(button),
            );
        }
        actions.into_any_element()
    }

    pub(super) fn render_files(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::Palette::new(self.prefs.effective_theme());
        let Some(pane) = self
            .active_pane()
            .filter(|p| matches!(p.spec, SessionSpec::Ssh { .. }))
        else {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .p(px(theme::SPACE_SECTION))
                        .text_color(p.muted)
                        .child(self.t("ssh_only")),
                )
                .into_any_element();
        };
        let owner = pane.owner;
        let listing_request = pane.files.request;
        let ui = self.prefs.ui_size;
        let mut content = div()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .flex_1()
            .bg(p.surface);
        if pane.state != ConnectionState::Connected {
            return content
                .p(px(theme::SPACE_PANEL))
                .text_color(p.muted)
                .child(self.t("files_wait_connection"))
                .into_any_element();
        }
        // Keep long diagnostics and symlink paths readable without letting them
        // consume the whole list. The only loading indicator is the refresh icon.
        if pane.files.error.is_some() || pane.files.link_target.is_some() {
            let mut feedback = div()
                .id("file-feedback")
                .flex_shrink_0()
                .max_h(relative(0.4))
                .overflow_y_scroll()
                .bg(p.subtle)
                .border_b_1()
                .border_color(p.border)
                .px(px(theme::SPACE_PANEL))
                .py(px(theme::SPACE_SMALL))
                .whitespace_normal();
            if let Some(error) = &pane.files.error {
                feedback = feedback.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::SPACE_CONTROL))
                        .child(
                            gpui::svg()
                                .path("icons/circle-alert.svg")
                                .size(px(ui))
                                .flex_none()
                                .text_color(p.error),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(p.error)
                                .child(error.clone()),
                        ),
                );
            }
            if let Some((link, target, directory, intent)) = pane.files.link_target.clone() {
                feedback = feedback
                    .child(self.t("symlink_hint"))
                    .child(format!("{link} → {target}"))
                    .child(
                        self.button("review-link", self.t("review_target"))
                            .disabled(!pane.file_listing_ready())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if this.live_file_list(owner, listing_request).is_some() {
                                    this.show_modal(
                                        Modal::FollowLink {
                                            owner,
                                            link: link.clone(),
                                            target: target.clone(),
                                            directory,
                                            intent,
                                        },
                                        w,
                                        cx,
                                    );
                                }
                            })),
                    );
            }
            content = content.child(feedback);
        }
        // Empty states are list content, never a footer that changes the viewport.
        let empty = if pane.files.loading || pane.files.error.is_some() {
            None
        } else if !pane.file_listing_ready() {
            Some((IconName::Info, "files_not_loaded"))
        } else if pane.files.entries.is_empty() {
            Some((IconName::FolderOpen, "empty_directory"))
        } else if pane.files.visible_entries().next().is_none() {
            Some((IconName::EyeOff, "files_hidden_only"))
        } else {
            None
        };
        let empty = empty.map(|(icon, key)| {
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(theme::SPACE_CONTROL))
                .px(px(theme::SPACE_PANEL))
                .py(px(theme::SPACE_CONTROL))
                .text_color(p.muted)
                .child(
                    gpui_component::Icon::new(icon)
                        .size(px(ui))
                        .text_color(p.muted),
                )
                .child(self.t(key))
                .when(key == "files_hidden_only", |row| {
                    row.child(
                        self.button("reveal-hidden-files", self.t("hidden"))
                            .ghost()
                            .primary()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this
                                    .live_file_list(owner, listing_request)
                                    .is_some_and(|list| !list.show_hidden)
                                {
                                    this.toggle_hidden_files(owner, cx);
                                }
                            })),
                    )
                })
        });
        let name_header = estimate_text_width(self.t("name"), ui);
        // Sortable headers are chromeless buttons: an always-reserved arrow slot
        // (the wrapper's icon size), the wrapper's 8px icon gap and its 1px
        // borders sit beside the label, so the label never shifts or clips.
        let sort_icon = (ui + 2.).min(20.);
        let sort_chrome = sort_icon + theme::SPACE_CONTROL + 2.;
        let text = cx.text_system().clone();
        let font_id = text.resolve_font(&gpui::font(self.prefs.ui_font.clone()));
        let advance = |ch: char| {
            text.advance(font_id, px(ui), ch)
                .ok()
                .map(|size| f32::from(size.width))
        };
        let size_header = crate::layout::fitted_column_width(
            "",
            self.t("size"),
            sort_chrome,
            ui,
            theme::SPACE_SMALL,
            advance,
        );
        let size_w = (72. * ui / 14. + pane.files.size_extra).max(size_header);
        // Every formatted mtime has the template's shape. Width comes from the UI
        // font's real glyph advances (each digit slot takes the widest digit), so
        // the column hugs its text; SPACE_SMALL absorbs sub-pixel rounding.
        let modified_w = crate::layout::fitted_column_width(
            "0000-00-00 00:00:00",
            self.t("modified"),
            sort_chrome,
            ui,
            theme::SPACE_SMALL,
            advance,
        );
        let sort_header = |column: crate::files::SortColumn, label: &'static str| {
            let direction = pane.files.sort.direction(column);
            let arrow = match direction {
                Some(true) => gpui_component::Icon::new(IconName::ArrowDown)
                    .size(px(sort_icon))
                    .text_color(p.accent)
                    .into_any_element(),
                Some(false) => gpui_component::Icon::new(IconName::ArrowUp)
                    .size(px(sort_icon))
                    .text_color(p.accent)
                    .into_any_element(),
                None => div().size(px(sort_icon)).flex_none().into_any_element(),
            };
            self.button(
                SharedString::from(format!("file-sort-{label}")),
                self.t(label),
            )
            .ghost()
            .chromeless()
            // Match the header text line instead of the 24px control tier so the
            // fixed header keeps its height at every font size.
            .h(px((ui * 1.62).ceil().max(20.)))
            .selected(direction.is_some())
            .tooltip(self.t("file_sort"))
            .icon_element(arrow)
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.file_panel(owner, listing_request).is_some() {
                    this.toggle_file_sort(owner, column, cx);
                }
            }))
            .into_any_element()
        };
        let action_size = file_action_size(ui);
        let action_w = file_action_width(ui);
        let panel = f32::from(pane.files.scroll.bounds().size.width);
        // Fixed 4px between size → modified and modified → actions (theme::SPACE_SMALL).
        let action_gap = theme::SPACE_SMALL;
        // The modified column keeps the same gap before it as the actions column.
        let overhead = theme::SPACE_PANEL * 2. + 18. + action_gap * 2.;
        let name_w = pane
            .files
            .name_extra
            .unwrap_or((panel - size_w - modified_w - action_w - overhead).max(140.))
            .max(name_header);
        let column_row = |row: Stateful<Div>,
                          prefix: &'static str,
                          name_cell: AnyElement,
                          second: AnyElement,
                          modified: AnyElement,
                          trailing: bool,
                          actions: AnyElement|
         -> Stateful<Div> {
            row.flex()
                .items_center()
                .px(px(theme::SPACE_PANEL))
                .min_w(px(name_w + size_w + modified_w + action_w + overhead))
                .child(name_cell)
                .child(
                    div()
                        .id((SharedString::from(prefix), 1usize))
                        .w(px(9.))
                        .h(px(22.))
                        .flex_shrink_0()
                        .when(trailing, |edge| {
                            edge.cursor_col_resize()
                                .hover(|d| d.bg(p.accent))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, _| {
                                        if let Some(pane) = this.pane_mut(owner) {
                                            pane.files.name_extra = Some(name_w);
                                        }
                                        this.resize = Some(Resize::FileName(owner));
                                    }),
                                )
                        }),
                )
                .child(
                    div()
                        .w(px(size_w))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .text_right()
                        .text_color(p.muted)
                        .child(second),
                )
                .child(
                    div()
                        .id((SharedString::from(prefix), 2usize))
                        .w(px(9.))
                        .h(px(22.))
                        .flex_shrink_0()
                        .when(trailing, |edge| {
                            edge.cursor_col_resize()
                                .hover(|d| d.bg(p.accent))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, _| {
                                        this.resize = Some(Resize::FileSize(owner))
                                    }),
                                )
                        }),
                )
                .child(
                    div()
                        .ml(px(action_gap))
                        .w(px(modified_w))
                        .flex_shrink_0()
                        .flex()
                        .whitespace_nowrap()
                        .text_color(p.muted)
                        .child(modified),
                )
                .child(
                    div()
                        .ml(px(action_gap))
                        .w(px(action_w))
                        .flex_shrink_0()
                        .child(actions),
                )
        };
        let header = column_row(
            div().id("file-header"),
            "file-head",
            div()
                .w(px(name_w))
                .flex_shrink_0()
                .min_w(px(name_header))
                .flex()
                .items_center()
                // Align to the leading edge of the type icon, not the text.
                .child(self.t("name"))
                .into_any_element(),
            sort_header(crate::files::SortColumn::Size, "size"),
            sort_header(crate::files::SortColumn::Modified, "modified"),
            true,
            div().child(self.t("actions")).into_any_element(),
        )
        .bg(p.subtle)
        .text_color(p.muted)
        .flex_shrink_0()
        .py(px(theme::SPACE_SMALL))
        .border_b_1()
        .border_color(p.border);
        let rows = pane.files.visible_entries().map(|entry| {
            let path = entry.path.clone();
            let selected = pane.files.selected.contains(&path);
            let lead = selected && pane.files.selected.lead() == Some(path.as_str());
            let size = if entry.directory {
                "—".into()
            } else {
                entry.size.map_or_else(|| "—".into(), crate::monitor::bytes)
            };
            let kind = if entry.directory {
                "icons/folder-closed.svg"
            } else {
                "icons/file.svg"
            };
            let tooltip = path.clone();
            let name = div()
                .id(SharedString::from(format!("file-name-{path}")))
                .tooltip(move |window, cx| {
                    gpui_component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
                })
                .w(px(name_w))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(theme::SPACE_CONTROL))
                .child(
                    gpui::svg()
                        .path(kind)
                        .flex_none()
                        .size(px(sort_icon))
                        .text_color(if entry.directory { p.accent } else { p.muted }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .child(entry.name.clone()),
                )
                .when(entry.symlink, |cell| {
                    cell.child(
                        gpui::svg()
                            .path("icons/link-2.svg")
                            .size(px(ui))
                            .flex_none()
                            .text_color(p.muted),
                    )
                });
            let row =
                controls::Button::selectable_row(SharedString::from(path.clone()), p, selected)
                    .when(!pane.file_listing_ready(), |row| {
                        row.cursor_not_allowed().text_color(p.muted)
                    });
            let click_path = path.clone();
            let rc_path = path.clone();
            column_row(
                row,
                "file-body",
                name.into_any_element(),
                div().child(size).into_any_element(),
                div()
                    .child(crate::files::format_modified(entry.modified))
                    .into_any_element(),
                false,
                self.render_file_row_actions(pane, entry, action_size, p, cx),
            )
            .py(px(theme::SPACE_SMALL))
            // The keyboard endpoint is distinct within a range. Painting the
            // mark out of flow leaves all four columns exactly where they were.
            .when(lead, |row| {
                row.relative().child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(theme::SPACE_SMALL))
                        .bg(p.accent),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.file_row_action(
                        owner,
                        listing_request,
                        &path,
                        event.modifiers.shift,
                        event.modifiers.control || event.modifiers.platform,
                        false,
                        window,
                        cx,
                    );
                }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if this.tab_strip.suppress_click.is_some() && matches!(event, ClickEvent::Mouse(_))
                {
                    return;
                }
                // Selection happened on mouse down. Only an unmodified double
                // click or keyboard activation should open the row.
                let modifiers = event.modifiers();
                if matches!(event, ClickEvent::Keyboard(_))
                    || (event.click_count() >= 2
                        && !modifiers.shift
                        && !modifiers.control
                        && !modifiers.platform)
                {
                    this.file_row_action(
                        owner,
                        listing_request,
                        &click_path,
                        false,
                        false,
                        true,
                        window,
                        cx,
                    );
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| {
                    // A right-click within the selection keeps the whole range.
                    let Some(list) = this.live_file_list(owner, listing_request) else {
                        return;
                    };
                    if !list.selected.contains(&rc_path) {
                        let visible = list.visible_paths();
                        if !list.selected.click(&visible, &rc_path, false, false) {
                            return;
                        }
                    }
                    list.focus.focus(window);
                    cx.notify();
                }),
            )
        });
        content = content.child(
            // Non-scrolling shell for the columns stage and its horizontal
            // indicator; the bar overlays the stage bottom edge instead of
            // living in a second flex child (which halved the list height).
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(
                    // Horizontal stage: the fixed header and the rows share
                    // this X-scroll so the columns stay aligned while only
                    // the rows scroll vertically beneath the header.
                    div()
                        .id("files-columns")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_x_scroll()
                        .track_scroll(&pane.files.scroll_x)
                        .child(header)
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_1()
                                .min_h_0()
                                .child(
                                    div()
                                        .id("file-list")
                                        // The explicit full height keeps the
                                        // viewport definite inside the wrapper
                                        // so vertical overflow scrolls.
                                        .h_full()
                                        .track_focus(&pane.files.focus.clone().tab_stop(true))
                                        .key_context("MantaSHFiles")
                                        .on_action(cx.listener(
                                            move |this,
                                                  _: &gpui_component::input::SelectAll,
                                                  _,
                                                  cx| {
                                                this.select_all_files(owner, listing_request, cx);
                                                cx.stop_propagation();
                                            },
                                        ))
                                        .on_key_down(cx.listener(
                                            move |this, event: &KeyDownEvent, window, cx| {
                                                match event.keystroke.key.as_str() {
                                                    "up" | "down" | "home" | "end" => {
                                                        let Some(list) = this
                                                            .live_file_list(owner, listing_request)
                                                        else {
                                                            return;
                                                        };
                                                        let visible = list.visible_paths();
                                                        if visible.is_empty() {
                                                            return;
                                                        }
                                                        let current =
                                                            list.selected.lead().and_then(|path| {
                                                                visible
                                                                    .iter()
                                                                    .position(|p| *path == *p)
                                                            });
                                                        let last = visible.len() - 1;
                                                        let index =
                                                            match event.keystroke.key.as_str() {
                                                                "home" => 0,
                                                                "end" => last,
                                                                "down" => current.map_or(0, |i| {
                                                                    (i + 1).min(last)
                                                                }),
                                                                _ => current.map_or(last, |i| {
                                                                    i.saturating_sub(1)
                                                                }),
                                                            };
                                                        this.file_row_action(
                                                            owner,
                                                            listing_request,
                                                            &visible[index],
                                                            event.keystroke.modifiers.shift,
                                                            event.keystroke.modifiers.control
                                                                || event
                                                                    .keystroke
                                                                    .modifiers
                                                                    .platform,
                                                            false,
                                                            window,
                                                            cx,
                                                        );
                                                        if let Some(pane) = this.pane(owner) {
                                                            let scroll = &pane.files.scroll;
                                                            if let Some(bounds) =
                                                                scroll.bounds_for_item(index)
                                                            {
                                                                let mut offset = scroll.offset();
                                                                if bounds.top() + offset.y
                                                                    < scroll.bounds().top()
                                                                {
                                                                    offset.y =
                                                                        scroll.bounds().top()
                                                                            - bounds.top();
                                                                } else if bounds.bottom() + offset.y
                                                                    > scroll.bounds().bottom()
                                                                {
                                                                    offset.y =
                                                                        scroll.bounds().bottom()
                                                                            - bounds.bottom();
                                                                }
                                                                scroll.set_offset(offset);
                                                            }
                                                        }
                                                        cx.stop_propagation();
                                                    }
                                                    "escape" => {
                                                        this.clear_file_selection(
                                                            owner,
                                                            listing_request,
                                                            window,
                                                            cx,
                                                        );
                                                        cx.stop_propagation();
                                                    }
                                                    "enter" => {
                                                        let path = this
                                                            .pane(owner)
                                                            .filter(|p| p.files.selected.len() == 1)
                                                            .and_then(|p| {
                                                                p.files
                                                                    .selected
                                                                    .iter()
                                                                    .next()
                                                                    .cloned()
                                                            });
                                                        if let Some(path) = path {
                                                            this.file_row_action(
                                                                owner,
                                                                listing_request,
                                                                &path,
                                                                false,
                                                                false,
                                                                true,
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                        cx.stop_propagation();
                                                    }
                                                    _ => {}
                                                }
                                            },
                                        ))
                                        .relative()
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .track_scroll(&pane.files.scroll)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, window, cx| {
                                                // Only blank space reaches here; rows stop
                                                // propagation after handling their own click.
                                                this.clear_file_selection(
                                                    owner,
                                                    listing_request,
                                                    window,
                                                    cx,
                                                );
                                            }),
                                        )
                                        .children(empty)
                                        .children(rows),
                                )
                                // Same persistent position indicator as the
                                // connection library list: always visible, drag or
                                // click the track to jump. A child of the scroll
                                // container itself scrolls away with the rows, so
                                // it must hang on this non-scrolling wrapper.
                                .child(self.overlay_scrollbar(
                                    "file-list-scrollbar",
                                    pane.files.scroll.clone(),
                                    Resize::FileScroll(owner),
                                    cx,
                                ))
                                // One menu for the whole list: right-clicking a
                                // row merges it into the selection first (the row
                                // handler runs before the deferred menu build), and
                                // right-clicking blank space keeps the current
                                // selection, so the menu always reflects live
                                // state read through the workbench entity.
                                .context_menu({
                                    let entity = cx.entity();
                                    move |menu, _, menu_cx| {
                                        entity.read(menu_cx).file_context_menu(
                                            menu,
                                            owner,
                                            listing_request,
                                        )
                                    }
                                }),
                        ),
                )
                // The horizontal indicator overlays the stage's bottom edge on
                // the non-scrolling shell — same arrangement as the tree pane.
                .child(self.overlay_scrollbar_x(
                    "files-columns-scrollbar-x",
                    pane.files.scroll_x.clone(),
                    Resize::FileScrollX(owner),
                    cx,
                )),
        );
        content.into_any_element()
    }
    /// Capture the current selection as this session's copy or move buffer.
    pub(super) fn mark_file_selection(
        &mut self,
        owner: Owner,
        mode: ClipboardMode,
        cx: &mut Context<Self>,
    ) {
        let paths = self
            .pane(owner)
            .map(|pane| pane.files.selected_paths())
            .unwrap_or_default();
        self.mark_file_targets(owner, paths, mode, cx);
    }
    /// Paste the buffer into the directory on screen. Copy collisions are
    /// rejected by the worker; a move is also refused here, before any request,
    /// when it targets its own directory, a folder inside itself, or a name the
    /// listing already holds. The worker repeats every check before renaming.
    pub(super) fn paste_file_clipboard(&mut self, owner: Owner, cx: &mut Context<Self>) {
        let Some(pane) = self.pane(owner) else {
            return;
        };
        let Some(clipboard) = pane
            .files
            .clipboard
            .clone()
            .filter(|clipboard| clipboard.owner == owner)
        else {
            return;
        };
        let origin = FileSnapshot::capture(pane, Vec::new());
        let target = origin.directory.clone();
        let operation = match clipboard.mode {
            ClipboardMode::Copy => crate::services::FileOperation::Copy(clipboard.sources, target),
            ClipboardMode::Move => {
                // One move at a time per session: its receipt consumes the buffer.
                if pane.files.pending.values().any(|pending| {
                    matches!(pending.operation, crate::services::FileOperation::Move(..))
                }) {
                    return;
                }
                let refusal = match files::plan_move(&clipboard.sources, &target) {
                    Ok(plan) => {
                        let conflicts = files::move_conflicts(&plan, |destination| {
                            pane.files
                                .entries
                                .iter()
                                .any(|entry| entry.path == destination)
                        });
                        (!conflicts.is_empty()).then(|| {
                            let names: Vec<&str> = conflicts
                                .iter()
                                .map(|path| path.rsplit('/').next().unwrap_or(path))
                                .collect();
                            format!("{}: {}", self.t("paste_exists"), names.join(", "))
                        })
                    }
                    Err(files::MoveRejection::SameDirectory) => {
                        Some(self.t("move_same_directory").to_string())
                    }
                    Err(files::MoveRejection::IntoItself(path)) => Some(format!(
                        "{}: {}",
                        self.t("move_into_itself"),
                        path.rsplit('/').next().unwrap_or(&path)
                    )),
                    Err(files::MoveRejection::DuplicateName(name)) => {
                        Some(format!("{}: {name}", self.t("move_duplicate")))
                    }
                    Err(error) => Some(format!("{}: {error}", self.t("move_failed"))),
                };
                if let Some(message) = refusal {
                    self.file_paste_refused(owner, message, cx);
                    return;
                }
                crate::services::FileOperation::Move(clipboard.sources, target)
            }
        };
        self.submit_file_operation(origin, operation, false, cx);
    }
    /// Expand a tree directory (always fetching the freshest listing) or
    /// collapse it (releasing the cached subtree so memory and row state
    /// stay bounded no matter how much was browsed).
    pub(super) fn tree_toggle(&mut self, owner: Owner, path: &str, cx: &mut Context<Self>) {
        let ui = self.prefs.ui_size;
        let reveal_snapshot = self.tree_reveal.borrow().clone();
        let Some(pane) = self.pane_mut(owner) else {
            return;
        };
        if !matches!(pane.spec, SessionSpec::Ssh { .. }) || pane.state != ConnectionState::Connected
        {
            return;
        }
        if pane.files.tree_expanded.contains(path) {
            // Collapse: drop this node's children and every cached descendant
            // beneath it — nested caches, expanded marks and reveal anchors
            // under a collapsed node are unreachable until re-expanded (which
            // refetches anyway), so keeping them only bloats scrolling.
            let prefix = format!("{}/", path.trim_end_matches('/'));
            pane.files
                .tree_children
                .retain(|key, _| key != path && !key.starts_with(&prefix));
            pane.files
                .tree_expanded
                .retain(|key| key != path && !key.starts_with(&prefix));
            pane.files.tree_expanded.remove(path);
            // Drop a pending reveal whose target just left the rows: the
            // consumer re-queues unreachable targets every frame.
            let stale_reveal = match reveal_snapshot {
                Some((reveal_owner, ref reveal_path))
                    if reveal_owner == owner
                        && !pane
                            .files
                            .tree_rows
                            .iter()
                            .any(|(candidate, _)| candidate == reveal_path) =>
                {
                    true
                }
                _ => false,
            };
            pane.files.rebuild_tree_rows(ui);
            // Re-anchor the virtual list like a directory refresh does
            // (scroll_to_item normalizes the list state); a stale deep offset
            // left the scrolled state heavy until the next listing.
            pane.files
                .tree_scroll
                .scroll_to_item(0, gpui::ScrollStrategy::Top);
            let _ = pane;
            if stale_reveal {
                self.tree_reveal.borrow_mut().take();
            }
            cx.notify();
            return;
        }
        let _ = pane;
        self.tree_expand(owner, path, cx);
    }
    /// Expand one tree node and fetch its children. `tree_toggle` uses this
    /// for its expand path, and the first-listing root auto-load calls it
    /// directly so an already-expanded root still fetches instead of taking
    /// the collapse branch.
    pub(super) fn tree_expand(&mut self, owner: Owner, path: &str, cx: &mut Context<Self>) {
        let ui = self.prefs.ui_size;
        let Some(pane) = self.pane_mut(owner) else {
            return;
        };
        if !matches!(pane.spec, SessionSpec::Ssh { .. }) || pane.state != ConnectionState::Connected
        {
            return;
        }
        // Expand: even a cached node refetches so the listing is current;
        // the fetch keeps showing the cached children until it lands.
        let request = Id::new_v4();
        pane.files.tree_request = Some((request, path.to_string()));
        pane.files.tree_expanded.insert(path.to_string());
        pane.files.rebuild_tree_rows(ui);
        let path = path.to_string();
        self.backend.list_files(owner, request, path);
        cx.notify();
    }
    /// Render one flattened tree row. The uniform list only calls this for
    /// visible indexes, so mouse handlers resolve live state through the
    /// workbench entity without rebuilding off-screen descendants.
    pub(super) fn render_tree_row(
        &self,
        owner: Owner,
        path: &str,
        depth: usize,
        content_width: f32,
        entity: Entity<Workbench>,
    ) -> Stateful<Div> {
        let p = theme::Palette::new(self.prefs.effective_theme());
        let pane = self.pane(owner);
        let connected = pane.is_some_and(|pane| pane.state == ConnectionState::Connected);
        let request = pane.and_then(|pane| pane.files.request);
        let expanded = pane.is_some_and(|pane| pane.files.tree_expanded.contains(path));
        let has_children = pane.is_some_and(|pane| pane.files.tree_children.contains_key(path));
        let tree_loading = pane.is_some_and(|pane| {
            pane.files
                .tree_request
                .as_ref()
                .is_some_and(|(_, pending)| pending == path)
        });
        let node_loading = pane.is_some_and(|pane| {
            pane.files.loading
                && pane
                    .files
                    .tree_loading_path
                    .as_ref()
                    .is_some_and(|pending| pending == path)
        });
        let is_current = pane.is_some_and(|pane| pane.files.path == path);
        let name = path.rsplit('/').next().unwrap_or(path);
        let display: SharedString = if name.is_empty() {
            "/".into()
        } else {
            name.to_string().into()
        };
        let row_height = self.prefs.ui_size + 6.;
        let indent = depth as f32 * 14. + theme::SPACE_SMALL;
        let row_path = path.to_string();
        let toggle_path = row_path.clone();
        let toggle_entity = entity.clone();
        let click_path = row_path.clone();
        let click_entity = entity;
        let mut row = controls::Button::selectable_row(
            SharedString::from(format!("tree:{path}")),
            p,
            is_current,
        )
        .flex()
        .flex_shrink_0()
        .w(px(content_width))
        .h(px(row_height))
        .items_center()
        .gap(px(theme::SPACE_SMALL))
        .pl(px(indent))
        .pr(px(theme::SPACE_SMALL))
        .when(!connected, |row| row.cursor_not_allowed())
        .on_click(move |_, _, cx| {
            click_entity.update(cx, |this, cx| {
                let Some(pane) = this.file_panel(owner, request) else {
                    return;
                };
                let already_expanded = pane.files.tree_expanded.contains(&click_path);
                if let Some(pane) = this.active_pane_mut() {
                    pane.files.tree_loading_path = Some(click_path.clone());
                }
                this.navigate(owner, Some(click_path.clone()), cx);
                if !already_expanded {
                    this.tree_toggle(owner, &click_path, cx);
                }
            });
        });
        row = row.child(
            controls::Button::row(SharedString::from(format!("tree-chev:{path}")), p)
                .flex()
                .items_center()
                .justify_center()
                .size(px(self.prefs.ui_size + 2.))
                .flex_shrink_0()
                .rounded(px(theme::SPACE_SMALL))
                .when(!connected || tree_loading, |chevron| {
                    chevron.cursor_not_allowed()
                })
                .when(connected && !tree_loading, |chevron| {
                    chevron.on_mouse_down(MouseButton::Left, move |_, _, cx| {
                        toggle_entity.update(cx, |this, cx| {
                            if this.file_panel(owner, request).is_some() {
                                this.tree_toggle(owner, &toggle_path, cx);
                            }
                        });
                        cx.stop_propagation();
                    })
                })
                .child(if tree_loading {
                    div().text_color(p.muted).child("…").into_any_element()
                } else if has_children || expanded {
                    gpui::svg()
                        .path(if expanded {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        })
                        .size(px(self.prefs.ui_size - 2.))
                        .text_color(p.muted)
                        .into_any_element()
                } else {
                    div().into_any_element()
                }),
        );
        // The folder icon enters its loading state for BOTH fetch paths:
        // a row click driving the list (node_loading) and a chevron expand
        // fetching this node's children (tree_loading).
        row.child(if node_loading || tree_loading {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(self.prefs.ui_size))
                .flex_none()
                .child(gpui_component::spinner::Spinner::new().color(p.accent))
                .into_any_element()
        } else {
            gpui::svg()
                .path(if expanded {
                    "icons/folder-open.svg"
                } else {
                    "icons/folder-closed.svg"
                })
                .flex_none()
                .size(px(self.prefs.ui_size))
                .text_color(if is_current { p.accent } else { p.muted })
                .into_any_element()
        })
        .child(
            div()
                .text_color(if is_current { p.accent } else { p.text })
                .whitespace_nowrap()
                .child(display),
        )
    }

    /// Transfer history as the transfers dialog body: one row per record
    /// (status | path | size | actions), separated by hairlines, scoped to
    /// the opening tab's session. Removal lives in the dialog footer;
    /// the modal body handles scrolling.
    pub(super) fn render_transfers(&self, owner: Owner, cx: &mut Context<Self>) -> AnyElement {
        let p = theme::Palette::new(self.prefs.effective_theme());
        let records: Vec<&TransferRecord> = self
            .transfers
            .iter()
            .rev()
            .filter(|task| task.session == Some(owner.session))
            .collect();
        if records.is_empty() {
            return div()
                .p(px(theme::SPACE_SECTION))
                .text_color(p.muted)
                .child(self.t("transfer_empty"))
                .into_any_element();
        }
        div()
            .id("transfers")
            .flex()
            .flex_col()
            .children(records.iter().enumerate().map(|(index, task)| {
                let task = *task;
                let id = task.id;
                // Running tasks share the transfer dialog's determinate chart;
                // unknown totals use a spinner, with details available on hover.
                let direction_key = if task.upload {
                    "uploading"
                } else {
                    "downloading"
                };
                let status: AnyElement = match (task.upload, &task.state) {
                    (_, TransferState::Running) => {
                        let fraction = super::transfer_paths::transfer_progress_fraction(
                            task.bytes, task.total,
                        );
                        let tooltip = match fraction {
                            Some(value) => {
                                format!("{} {}%", self.t(direction_key), (value * 100.) as u32)
                            }
                            None => format!(
                                "{} {}",
                                self.t(direction_key),
                                crate::monitor::bytes(task.bytes)
                            ),
                        };
                        let progress = match fraction {
                            Some(value) => self.transfer_progress_ring(value),
                            None => gpui_component::spinner::Spinner::new()
                                .with_size(px(14.))
                                .color(p.accent)
                                .into_any_element(),
                        };
                        div()
                            .id(("transfer-progress", id.as_u128() as u64))
                            .w(px(24.))
                            .h(px(24.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(move |window, cx| {
                                gpui_component::tooltip::Tooltip::new(tooltip.clone())
                                    .build(window, cx)
                            })
                            .child(progress)
                            .into_any_element()
                    }
                    (upload, TransferState::Completed) => gpui::svg()
                        .path(if upload {
                            "icons/upload.svg"
                        } else {
                            "icons/download.svg"
                        })
                        .size(px(14.))
                        .flex_shrink_0()
                        .text_color(p.meter_green)
                        .into_any_element(),
                    (_, state) => {
                        let key = match state {
                            TransferState::Queued => "queued",
                            TransferState::Failed => "failed",
                            TransferState::Cancelled => "cancelled",
                            TransferState::Interrupted => "interrupted",
                            _ => "completed",
                        };
                        let color = match state {
                            TransferState::Queued => p.muted,
                            _ => p.error,
                        };
                        div()
                            .text_color(color)
                            .child(self.t(key))
                            .into_any_element()
                    }
                };
                // Active tasks can be cancelled; failed tasks can be retried,
                // and completed downloads can be revealed locally.
                let mut actions = div().flex().items_center().gap(px(8.)).flex_shrink_0();
                if task.state.active() {
                    actions = actions.child(
                        self.button(("cancel-transfer", id.as_u128() as u64), self.t("cancel"))
                            .warning()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cancel_transfer(id, cx);
                            })),
                    );
                } else {
                    if matches!(
                        task.state,
                        TransferState::Failed
                            | TransferState::Interrupted
                            | TransferState::Cancelled
                    ) {
                        let record = task.clone();
                        actions = actions.child(
                            self.button(("retry-transfer", id.as_u128() as u64), self.t("retry"))
                                .primary()
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.retry_transfer(record.clone(), w, cx)
                                })),
                        );
                    }
                    if !task.upload && task.state == TransferState::Completed {
                        let local = task.local.clone();
                        actions = actions.child(
                            self.button(("reveal-transfer", id.as_u128() as u64), "")
                                .svg_icon("icons/folder-search.svg")
                                .ghost()
                                .tooltip(self.t("reveal"))
                                .on_click(move |_, _, cx| {
                                    cx.reveal_path(std::path::Path::new(&local))
                                }),
                        );
                    }
                }
                let row_selected = self.transfer_selected.contains(&task.id);
                let select_id = task.id;
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .py(px(8.))
                    .when(row_selected, |row| row.bg(p.selected))
                    .when(index + 1 < records.len(), |row| {
                        row.border_b_1().border_color(p.border)
                    })
                    // Row selection follows the library-list rules: plain
                    // click selects one, Shift extends from the anchor,
                    // Cmd/Ctrl toggles. Action buttons sit behind their own
                    // mouse-down guard below so clicks there never select.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            let visible: Vec<Id> = this
                                .transfers
                                .iter()
                                .rev()
                                .filter(|task| task.session == Some(owner.session))
                                .map(|task| task.id)
                                .collect();
                            let Some(index) = visible.iter().position(|row| *row == select_id)
                            else {
                                return;
                            };
                            let additive = event.modifiers.control || event.modifiers.platform;
                            if event.modifiers.shift {
                                let anchor = this
                                    .transfer_anchor
                                    .or_else(|| this.transfer_selected.iter().next().copied())
                                    .filter(|anchor| visible.contains(anchor))
                                    .unwrap_or(select_id);
                                if let Some(start) = visible.iter().position(|row| *row == anchor) {
                                    if !additive {
                                        this.transfer_selected.clear();
                                    }
                                    for row in &visible[start.min(index)..=start.max(index)] {
                                        this.transfer_selected.insert(*row);
                                    }
                                }
                            } else if additive {
                                if this.transfer_selected.contains(&select_id) {
                                    this.transfer_selected.remove(&select_id);
                                } else {
                                    this.transfer_selected.insert(select_id);
                                }
                            } else {
                                this.transfer_selected.clear();
                                this.transfer_selected.insert(select_id);
                            }
                            if !event.modifiers.shift {
                                this.transfer_anchor = Some(select_id);
                            }
                            cx.notify();
                        }),
                    )
                    // Status column: content-sized, leftmost.
                    .child(div().flex().items_center().flex_shrink_0().child(status))
                    // Wrap the remote path within its column, including long filenames.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .child(task.remote.clone()),
                    )
                    // Size column
                    .child(
                        div()
                            .w(px(90.))
                            .flex()
                            .justify_end()
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .text_color(p.muted)
                            .child(crate::monitor::bytes(task.total.unwrap_or(task.bytes))),
                    )
                    .child(
                        // Guard the action buttons from row selection, the
                        // same interception the connection rows use.
                        div()
                            .flex()
                            .items_center()
                            .flex_shrink_0()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(actions),
                    )
                    .when_some(task.error.clone(), |row, error| {
                        // w_full forces the error onto its own line under the row.
                        row.child(div().w_full().min_w_0().text_color(p.error).child(error))
                    })
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod file_panel_tests {
    use super::super::i18n;
    use super::{FILE_ROW_ACTIONS, can_preview, file_action_width, file_toolbar_width};
    use crate::{
        files::{EDIT_LIMIT, FileEntry},
        model::Language,
    };

    #[test]
    fn direct_actions_keep_the_header_width_and_order() {
        assert_eq!(
            FILE_ROW_ACTIONS.map(|(key, _, _)| key),
            ["preview", "rename", "copy", "move", "download", "delete"]
        );
        assert_eq!(file_action_width(14.), 140.);
        assert_eq!(file_action_width(18.), 164.);
    }

    #[test]
    fn toolbar_budgets_a_full_count_before_the_first_selection() {
        // Half of the 960px minimum window remains beside a maximized overview.
        for language in [Language::Zh, Language::En] {
            let count = format!("999 {}", i18n::text(language, "selected"));
            let paste = format!("{} (999)", i18n::text(language, "move_here"));
            for ui in [12., 14., 18.] {
                assert!(file_toolbar_width(ui, &count, None) <= 480.);
                let with_paste = file_toolbar_width(ui, &count, Some(&paste));
                assert!(with_paste > 480. && with_paste < 960.);
            }
        }
    }

    #[test]
    fn preview_button_and_context_menu_share_the_size_boundary() {
        let mut entry = FileEntry {
            name: "sample".into(),
            path: "/sample".into(),
            directory: true,
            symlink: false,
            size: None,
            modified: None,
            permissions: None,
        };
        assert!(!can_preview(&entry));
        entry.directory = false;
        assert!(can_preview(&entry));
        entry.size = Some(EDIT_LIMIT);
        assert!(can_preview(&entry));
        entry.size = Some(EDIT_LIMIT + 1);
        assert!(!can_preview(&entry));
    }
}
