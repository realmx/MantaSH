//! Per-session controls. A status is never itself a disconnect button.
use super::*;
use gpui_component::{Icon, IconName, tooltip::Tooltip};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SessionAction {
    Disconnect,
    Cancel,
    Reconnect,
}

/// A single state mapping keeps the tab, toolbar and click-time guard in sync.
pub(super) fn session_status(state: &ConnectionState) -> (&'static str, SessionAction) {
    use ConnectionState::*;
    match state {
        Connected => ("connected", SessionAction::Disconnect),
        Connecting => ("connecting", SessionAction::Cancel),
        HostVerification => ("verification", SessionAction::Cancel),
        CredentialsRequired => ("enter_password", SessionAction::Cancel),
        Authenticating => ("authenticating", SessionAction::Cancel),
        Restored => ("restored", SessionAction::Reconnect),
        Disconnected => ("disconnected", SessionAction::Reconnect),
        Cancelled => ("cancelled", SessionAction::Reconnect),
        Failed(_) => ("failed", SessionAction::Reconnect),
    }
}

impl SessionAction {
    pub(super) fn dot(self, p: theme::Palette) -> Hsla {
        match self {
            Self::Disconnect => p.meter_green,
            Self::Cancel => p.meter_blue,
            Self::Reconnect => p.meter_red,
        }
    }
}

pub(super) fn divider(p: theme::Palette) -> Div {
    div()
        .flex_none()
        .w(px(1.))
        .h(px(theme::SPACE_SECTION))
        .bg(p.border)
}

/// Render both native SVG masks at one optical size; all window surfaces use
/// the same wing geometry as the app icon, independent of system DPI.
pub(super) fn app_mark(size: f32, palette: theme::Palette) -> Div {
    let wing = |path: &'static str, tint: Hsla| {
        gpui::svg()
            .path(path)
            .absolute()
            .inset_0()
            .size(px(size))
            .text_color(tint)
    };
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(wing("icons/wing-left.svg", palette.accent))
        .child(wing("icons/wing-right.svg", palette.buttons.success.ink))
}

impl Workbench {
    pub(super) fn shortcut_hint(&self, key: &str, shortcut: &str) -> String {
        let modifier = if cfg!(target_os = "macos") {
            "⌘"
        } else {
            "Ctrl+Shift+"
        };
        format!("{}  {}{}", self.t(key), modifier, shortcut)
    }

    pub(super) fn focus_button(&self, owner: Owner, cx: &mut Context<Self>) -> controls::Button {
        let focused = self.terminal_only();
        let key = if focused {
            "restore_layout"
        } else {
            "focus_terminal"
        };
        let keys = if cfg!(target_os = "macos") {
            "⇧⌘↩"
        } else {
            "Ctrl+Shift+Enter"
        };
        self.toolbar_icon(
            ("focus-terminal", owner.session.as_u128() as u64),
            self.controls_height(),
            format!("{}  {}", self.t(key), keys),
        )
        .icon(if focused {
            IconName::Minimize
        } else {
            IconName::Maximize
        })
        .ghost()
        .selected(focused)
        .on_click(cx.listener(move |this, _, window, cx| {
            if this.activate_pane(owner, window, cx) {
                this.toggle_terminal_focus(window, cx);
            }
        }))
    }

    /// A stale title or zoom button must not change tabs or claim a replacement attempt.
    pub(super) fn activate_pane(
        &mut self,
        owner: Owner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.modal.is_some() {
            return false;
        }
        let Some(index) = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.panes.iter().position(|p| p.owner == owner))
        else {
            return false;
        };
        if self.tabs[self.active].active != index {
            self.invalidate_commit_navigation();
            self.tabs[self.active].active = index;
            self.changed(cx);
        }
        self.focus_active(window, cx);
        true
    }

    fn run_session_action(
        &mut self,
        owner: Owner,
        action: SessionAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some()
            || !self.active_pane().is_some_and(|pane| {
                pane.owner == owner
                    && matches!(pane.spec, SessionSpec::Ssh { .. })
                    && session_status(&pane.state).1 == action
            })
        {
            return;
        }
        let state = match action {
            SessionAction::Reconnect => {
                return self.reconnect(owner, String::new(), false, window, cx);
            }
            SessionAction::Disconnect => ConnectionState::Disconnected,
            SessionAction::Cancel => ConnectionState::Cancelled,
        };
        self.backend.close(owner);
        // Use the same teardown as a remote hangup, including monitor and panel state.
        self.event(Event::State(owner, state), window, cx);
        self.focus_active(window, cx);
    }

    /// Lock only this live SSH attempt; stale toolbar actions cannot target its replacement.
    pub(super) fn toggle_input_lock(
        &mut self,
        owner: Owner,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal.is_some() {
            return;
        }
        let Some(terminal) = self
            .active_pane()
            .filter(|p| {
                p.owner == owner
                    && matches!(p.spec, SessionSpec::Ssh { .. })
                    && p.state == ConnectionState::Connected
            })
            .and_then(|p| p.terminal.clone())
        else {
            return;
        };
        terminal.update(cx, |view, cx| {
            if view.session.owner == owner && view.connected {
                view.toggle_input_lock(cx);
            }
        });
        self.focus_active(window, cx);
        cx.notify();
    }

    pub(super) fn render_terminal_toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(pane) = self.active_pane() else {
            return div().into_any_element();
        };
        let SessionSpec::Ssh { profile, .. } = &pane.spec else {
            return div().into_any_element();
        };
        let p = theme::Palette::new(self.prefs.effective_theme());
        let owner = pane.owner;
        let (status, action) = session_status(&pane.state);
        let connected = action == SessionAction::Disconnect;
        let locked = connected
            && pane
                .terminal
                .as_ref()
                .is_some_and(|t| t.read(cx).session.input_locked());
        let width = f32::from(self.body_bounds.size.width);
        // The session identity gets any spare width. Icon slots do not change
        // when the overview is resized, toggled or translated.
        let show_state = width >= self.prefs.ui_size * 42.;
        let icon_side = self.controls_height();
        // Reconnection picks up edits to the saved profile, unlike the live shell.
        let profile = if action == SessionAction::Reconnect && !pane.temporary_ssh {
            self.profiles
                .iter()
                .find(|p| p.id == profile.id)
                .unwrap_or(profile)
        } else {
            profile
        };
        let identity = format!("{}@{}", profile.username, profile.address());
        let mut detail = format!("{} · {}", self.t(status), identity);
        if let ConnectionState::Failed(reason) = &pane.state {
            detail.push_str(&format!(" · {reason}"));
        }
        let (name, key) = match action {
            SessionAction::Disconnect => ("disconnect-session", "disconnect"),
            SessionAction::Cancel => ("session-cancel", "cancel"),
            SessionAction::Reconnect => ("session-reconnect", "reconnect"),
        };
        let session_button = self
            .button((name, owner.session.as_u128() as u64), self.t(key))
            .when(action == SessionAction::Reconnect, |b| b.primary())
            .when(action != SessionAction::Reconnect, |b| b.ghost().warning())
            .tooltip(format!("{} · {}", self.t(key), identity))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.run_session_action(owner, action, window, cx)
            }));
        let files_visible = pane.files_open && !self.terminal_only();
        let system_visible = self.active_tool().is_some();
        let toolbar = div();
        #[cfg(debug_assertions)]
        let toolbar = toolbar.when(self.qa.is_some(), |bar| {
            let view = cx.entity();
            bar.on_children_prepainted(move |bounds, _, cx| {
                view.update(cx, |this, _| {
                    if let Some(qa) = &mut this.qa {
                        qa.session_controls = bounds;
                    }
                });
            })
        });
        toolbar
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::SPACE_SMALL))
            .px(px(theme::SPACE_CONTROL))
            .h(px(self.session_bar_height()))
            .border_b_1()
            .border_color(p.border)
            .bg(p.surface)
            .child(
                div()
                    .id("ssh-identity")
                    .flex()
                    .items_center()
                    .min_w_0()
                    .flex_1()
                    .gap(px(theme::SPACE_CONTROL))
                    .tooltip(move |w, cx| Tooltip::new(detail.clone()).build(w, cx))
                    .child(
                        div()
                            .flex_none()
                            .size(px(theme::SPACE_CONTROL))
                            .rounded_full()
                            .bg(action.dot(p)),
                    )
                    .when(show_state, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_color(match action {
                                    SessionAction::Disconnect => p.buttons.success.ink,
                                    SessionAction::Cancel => p.accent,
                                    SessionAction::Reconnect => p.error,
                                })
                                .child(self.t(if locked { "input_locked" } else { status })),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(identity),
                    ),
            )
            .child(session_button)
            .child(divider(p))
            .child(
                self.toolbar_icon(
                    ("terminal-input-lock", owner.session.as_u128() as u64),
                    icon_side,
                    self.t(if locked { "unlock_input" } else { "lock_input" }),
                )
                .svg_icon(if locked {
                    "icons/locked.svg"
                } else {
                    "icons/unlocked.svg"
                })
                .ghost()
                .when(locked, |button| button.warning())
                .selected(locked)
                .disabled(!connected || pane.terminal.is_none())
                .on_click(cx.listener(move |this, _, w, cx| this.toggle_input_lock(owner, w, cx))),
            )
            .child(
                self.button("ssh-encoding", pane.spec.encoding().label())
                    .ghost()
                    .tooltip(self.t("terminal_encoding"))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.show_modal(
                            Modal::Encoding {
                                owner: Some(owner),
                                document: None,
                            },
                            w,
                            cx,
                        )
                    })),
            )
            .child(
                self.toolbar_icon(
                    "ssh-files",
                    icon_side,
                    self.shortcut_hint(
                        if files_visible {
                            "hide_files"
                        } else {
                            "show_files"
                        },
                        "1",
                    ),
                )
                .svg_icon("icons/folder-tree.svg")
                .ghost()
                .selected(files_visible)
                .disabled(!connected)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_files_panel(cx))),
            )
            .child(
                self.toolbar_icon(
                    "ssh-history",
                    icon_side,
                    self.shortcut_hint("open_history", "2"),
                )
                .svg_icon("icons/history.svg")
                .ghost()
                .on_click(cx.listener(|this, _, w, cx| this.open_history(w, cx))),
            )
            .child(
                self.toolbar_icon(
                    "ssh-system",
                    icon_side,
                    self.shortcut_hint(
                        if system_visible {
                            "hide_system"
                        } else {
                            "show_system"
                        },
                        "3",
                    ),
                )
                .icon(IconName::ChartPie)
                .ghost()
                .selected(system_visible)
                .disabled(!connected)
                .on_click(cx.listener(|this, _, _, cx| this.set_tool(Tool::System, cx))),
            )
            .child(divider(p))
            .child(
                self.focus_button(owner, cx)
                    .disabled(!self.tabs[self.active].can_focus_terminal()),
            )
            .into_any_element()
    }

    pub(super) fn session_bar_height(&self) -> f32 {
        (self.prefs.ui_size * 1.45 + 14.).max(36.)
    }

    /// No PTY exists for a restored, not-yet-connected SSH tab. Do not paint over
    /// retained terminal output on subsequent attempts.
    pub(super) fn pending_session(&self, pane: &Pane) -> Div {
        let p = theme::Palette::new(self.prefs.effective_theme());
        let (status, action) = session_status(&pane.state);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(theme::SPACE_CONTROL))
            .text_color(p.muted)
            .child(
                Icon::new(IconName::SquareTerminal)
                    .size(px(32.))
                    .text_color(p.accent),
            )
            .child(self.t(status))
            .when(action == SessionAction::Reconnect, |view| {
                view.child(self.t("restored_hint"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{ConnectionState, SessionAction, session_status};

    #[test]
    fn each_session_state_offers_only_its_current_action() {
        use ConnectionState::*;
        assert_eq!(session_status(&Connected).1, SessionAction::Disconnect);
        for state in [
            Connecting,
            HostVerification,
            CredentialsRequired,
            Authenticating,
        ] {
            assert_eq!(session_status(&state).1, SessionAction::Cancel);
        }
        for state in [Restored, Disconnected, Cancelled, Failed(String::new())] {
            assert_eq!(session_status(&state).1, SessionAction::Reconnect);
        }
    }
}
