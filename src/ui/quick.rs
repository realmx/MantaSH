//! Native session switching and verified, non-persistent SSH destinations.
use super::*;
use controls::Button;
use gpui_component::{Icon, IconName, tooltip::Tooltip};
use std::{cell::Cell, net::Ipv6Addr};

/// The cursor follows an identity, never a duplicate label or a filtered row number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Tab(Id),
    Local,
    Saved(Id),
    Once,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    target: Target,
    label: SharedString,
    detail: SharedString,
}

#[derive(Default)]
struct JumpCache {
    query: SharedString,
    revision: u64,
    /// Dynamic tab labels, the local action and a possible typed destination precede saved rows.
    prefix: usize,
    rows: Rc<Vec<Entry>>,
}

/// All search state, including the prospective profile UUID, dies with this dialog.
pub(super) struct QuickJump {
    id: Id,
    pub(super) input: Entity<InputState>,
    selected: Cell<Option<Target>>,
    scroll: UniformListScrollHandle,
    cache: RefCell<JumpCache>,
}

fn port_number(text: &str) -> Option<u16> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok().filter(|port| *port != 0)
}

/// Parse data, not a command line. No shell, options other than -p, inline secrets,
/// trailing commands or ambiguous duplicate port declarations are accepted.
fn temporary_profile(query: &str, id: Id) -> Option<Profile> {
    if !query.contains('@') || query.len() > 512 || query.chars().any(char::is_control) {
        return None;
    }
    let words = query.split_whitespace().collect::<Vec<_>>();
    let (destination, explicit_port) = match words.as_slice() {
        [destination] | ["ssh", destination] => (*destination, None),
        ["ssh", "-p", port, destination] => (*destination, Some(port_number(port)?)),
        _ => return None,
    };
    let (user, address) = destination.split_once('@')?;
    if user.starts_with('-')
        || !user
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return None;
    }
    let (host, suffix) = if let Some(address) = address.strip_prefix('[') {
        let (literal, rest) = address.split_once(']')?;
        literal.parse::<Ipv6Addr>().ok()?;
        (
            literal,
            if rest.is_empty() {
                None
            } else {
                Some(rest.strip_prefix(':')?)
            },
        )
    } else if address.parse::<Ipv6Addr>().is_ok() {
        (address, None)
    } else {
        let (host, suffix) = address
            .split_once(':')
            .map_or((address, None), |(h, p)| (h, Some(p)));
        let name = host.strip_suffix('.').unwrap_or(host);
        if name.len() > 253
            || !name.split('.').all(|part| {
                !part.is_empty()
                    && part.len() <= 63
                    && !part.starts_with('-')
                    && !part.ends_with('-')
                    && part
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
            })
        {
            return None;
        }
        (host, suffix)
    };
    let port = match (explicit_port, suffix) {
        (Some(_), Some(_)) => return None,
        (Some(port), None) => port,
        (None, Some(port)) => port_number(port)?,
        (None, None) => 22,
    };
    let mut profile = Profile {
        id,
        name: String::new(),
        host: host.into(),
        port,
        username: user.into(),
    };
    profile.name = profile.address();
    profile.validate().ok()?;
    Some(profile)
}

fn matches_text(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query.split_whitespace().all(|term| text.contains(term))
}

fn cursor(rows: &[Entry], selected: Option<Target>) -> Option<usize> {
    selected
        .and_then(|target| rows.iter().position(|row| row.target == target))
        .or_else(|| (!rows.is_empty()).then_some(0))
}

impl QuickJump {
    fn composing(&self, window: &mut Window, cx: &mut App) -> bool {
        self.input.update(cx, |input, cx| {
            EntityInputHandler::marked_text_range(input, window, cx).is_some()
        })
    }
}

impl Workbench {
    /// Open from the title bar or the platform shortcut without interrupting another modal.
    pub(super) fn open_quick_jump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() || self.update_handoff_active() {
            return;
        }
        self.cancel_tab_drag(cx);
        let input = Self::input("", self.t("quick_search"), false, window, cx);
        let focus = input.focus_handle(cx);
        self.show_modal(
            Modal::QuickJump(QuickJump {
                id: Id::new_v4(),
                input,
                selected: Cell::new(None),
                scroll: UniformListScrollHandle::new(),
                cache: RefCell::default(),
            }),
            window,
            cx,
        );
        focus.focus(window);
    }

    /// Keep typed destinations first even when the same endpoint is already saved.
    /// Reuse the library snapshot on scroll, caret blinks and terminal-output frames.
    fn quick_rows(&self, jump: &QuickJump, cx: &App) -> Rc<Vec<Entry>> {
        let query = jump.input.read(cx).value();
        let terms = query.to_lowercase();
        let mut rows = Vec::new();
        if let Some(profile) = temporary_profile(&query, jump.id) {
            rows.push(Entry {
                target: Target::Once,
                label: format!("{}@{}", profile.username, profile.address()).into(),
                detail: "SSH".into(),
            });
        }
        for (index, tab) in self.tabs.iter().enumerate() {
            let Some(pane) = tab.panes.get(tab.active) else {
                continue;
            };
            let label = self.pane_label(pane);
            let detail = match &pane.spec {
                SessionSpec::Local { .. } => crate::titles::clean(&pane.directory, 4096),
                SessionSpec::Ssh { profile, .. } => profile.endpoint(),
            };
            if terms.is_empty()
                || matches_text(
                    &format!("{label} {detail} {} {}", tab.id, pane.owner.session),
                    &terms,
                )
            {
                rows.push(Entry {
                    target: Target::Tab(tab.id),
                    label: label.into(),
                    detail: format!("#{}  ·  {detail}", index + 1).into(),
                });
            }
        }
        let local = self.t("new_local");
        if matches_text(&format!("{local} {} local", self.prefs.local_shell), &terms) {
            rows.push(Entry {
                target: Target::Local,
                label: local.into(),
                detail: self.prefs.local_shell.clone().into(),
            });
        }
        let mut cache = jump.cache.borrow_mut();
        let reset = cache.query != query;
        if reset
            || cache.revision != self.metadata_revision
            || &cache.rows[..cache.prefix] != rows.as_slice()
        {
            if reset {
                jump.selected.set(None);
                jump.scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            cache.prefix = rows.len();
            rows.extend(
                self.profiles
                    .iter()
                    .filter(|p| terms.is_empty() || crate::connections::matches_query(p, &terms))
                    .map(|profile| Entry {
                        target: Target::Saved(profile.id),
                        label: profile.name.clone().into(),
                        detail: profile.endpoint().into(),
                    }),
            );
            cache.revision = self.metadata_revision;
            cache.query = query;
            cache.rows = Rc::new(rows);
        }
        cache.rows.clone()
    }

    fn step_quick_jump(&self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::QuickJump(jump)) = &self.modal else {
            return;
        };
        if jump.composing(window, cx) {
            return;
        }
        let rows = self.quick_rows(jump, cx);
        let Some(index) = cursor(&rows, jump.selected.get()) else {
            return;
        };
        let (next, strategy) = if backwards {
            (index.saturating_sub(1), ScrollStrategy::Top)
        } else {
            ((index + 1).min(rows.len() - 1), ScrollStrategy::Bottom)
        };
        jump.selected.set(Some(rows[next].target));
        jump.scroll.scroll_to_item(next, strategy);
        cx.stop_propagation();
        cx.notify();
    }

    /// Keyboard and pointer actions re-resolve the visible row and its live identity.
    /// A mouse release from a former dialog or a replaced endpoint must do nothing.
    fn run_quick_jump(
        &mut self,
        clicked: Option<(Id, &Entry)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Modal::QuickJump(jump)) = &self.modal else {
            return;
        };
        if jump.composing(window, cx) || self.update_handoff_active() {
            return;
        }
        let rows = self.quick_rows(jump, cx);
        let target = match clicked {
            Some((id, entry)) if id == jump.id && rows.contains(entry) => entry.target,
            Some(_) => return,
            None => {
                let Some(index) = cursor(&rows, jump.selected.get()) else {
                    return;
                };
                rows[index].target
            }
        };
        match target {
            Target::Tab(id) => {
                let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                self.dismiss_to_page(window, cx);
                self.invalidate_commit_navigation();
                self.active = index;
                self.focus_active(window, cx);
                self.changed(cx);
            }
            Target::Local => {
                self.dismiss_to_page(window, cx);
                self.new_local(window, cx);
            }
            Target::Saved(id) => {
                if let Some(profile) = self.profiles.iter().find(|p| p.id == id).cloned() {
                    self.open_saved(profile, true, window, cx);
                }
            }
            Target::Once => {
                let Some(profile) = temporary_profile(&jump.input.read(cx).value(), jump.id) else {
                    return;
                };
                if self.profiles.iter().any(|saved| saved.id == profile.id) {
                    return;
                }
                self.dismiss_to_page(window, cx);
                self.start_ssh_tab(profile, String::new(), true, window, cx);
            }
        }
    }

    pub(super) fn render_quick_jump(
        &self,
        jump: &QuickJump,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = theme::Palette::new(self.prefs.effective_theme());
        let rows = self.quick_rows(jump, cx);
        let highlighted = cursor(&rows, jump.selected.get());
        let id = jump.id;
        let view = cx.entity();
        let row_height = self.controls_height();
        // Keep the search field stationary as results narrow, including on small displays.
        let height = (row_height * (self.tabs.len() + self.profiles.len() + 1).clamp(3, 8) as f32)
            .min((f32::from(window.viewport_size().height) - 208.).max(row_height));
        let icon_size = (self.prefs.ui_size + 2.).min(20.);
        let results = div().relative().flex().flex_col().min_w_0().h(px(height));
        let results = if rows.is_empty() {
            results
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child(self.t("no_matches"))
        } else {
            results
                .child(
                    uniform_list("quick-results", rows.len(), move |range, _, cx| {
                        let workbench = view.read(cx);
                        range
                            .map(|index| {
                                let entry = rows[index].clone();
                                let (icon, action, color) = match entry.target {
                                    Target::Tab(_) => {
                                        (IconName::SquareTerminal, "quick_switch", p.meter_blue)
                                    }
                                    Target::Local => (IconName::Plus, "new_instance", p.accent),
                                    Target::Saved(_) => {
                                        (IconName::Globe, "connect_new_tab", p.buttons.success.ink)
                                    }
                                    Target::Once => {
                                        (IconName::Globe, "quick_once", p.buttons.warning.ink)
                                    }
                                };
                                let selected = highlighted == Some(index);
                                let tooltip = format!("{} · {}", entry.label, entry.detail);
                                let click_view = view.clone();
                                Button::selectable_row(("quick-item", index), p, selected)
                                    .flex()
                                    .items_center()
                                    .min_w_0()
                                    .w_full()
                                    .h(px(row_height))
                                    .px(px(theme::SPACE_CONTROL))
                                    .gap(px(theme::SPACE_CONTROL))
                                    .rounded(px(theme::SPACE_SMALL))
                                    .child(Icon::new(icon).size(px(icon_size)).text_color(color))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(entry.label.clone()),
                                    )
                                    .child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .text_color(p.muted)
                                            .child(entry.detail.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(if selected { p.accent } else { p.muted })
                                            .child(workbench.t(action)),
                                    )
                                    .tooltip(move |w, cx| {
                                        Tooltip::new(tooltip.clone()).build(w, cx)
                                    })
                                    .on_click(move |_, w, cx| {
                                        cx.stop_propagation();
                                        click_view.update(cx, |this, cx| {
                                            this.run_quick_jump(Some((id, &entry)), w, cx)
                                        });
                                    })
                            })
                            .collect::<Vec<_>>()
                    })
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .mr(px(theme::SPACE_CONTROL))
                    .track_scroll(jump.scroll.clone()),
                )
                .vertical_scrollbar(&jump.scroll)
        };
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(px(theme::SPACE_CONTROL))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers == Modifiers::default()
                    && matches!(event.keystroke.key.as_str(), "up" | "down")
                {
                    this.step_quick_jump(event.keystroke.key == "up", window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &gpui_component::input::Enter, w, cx| {
                    this.run_quick_jump(None, w, cx);
                }),
            )
            .child(
                self.input_box(&jump.input)
                    .text_size(px(self.prefs.ui_size))
                    .prefix(
                        Icon::new(IconName::Search)
                            .size(px(icon_size))
                            .text_color(p.muted),
                    ),
            )
            .child(results)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::SPACE_SMALL))
                    .pt(px(theme::SPACE_CONTROL))
                    .border_t_1()
                    .border_color(p.border)
                    .text_color(p.muted)
                    .child(self.t("quick_syntax"))
                    .child(self.t("quick_keys")),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Id, Target, cursor, matches_text, temporary_profile};

    #[test]
    fn structured_ssh_addresses_keep_case_ports_and_private_identity() {
        let id = Id::new_v4();
        let direct = temporary_profile("Alice@lab.example:2222", id).unwrap();
        assert_eq!(
            direct,
            temporary_profile("  ssh  -p 2222 Alice@lab.example ", id).unwrap()
        );
        assert_eq!(direct.id, id);
        assert_eq!(direct.username, "Alice");
        assert_eq!(direct.host, "lab.example");
        assert_eq!(direct.name, "lab.example:2222");
        assert_eq!(temporary_profile("ssh ops@localhost", id).unwrap().port, 22);
        assert_eq!(
            temporary_profile("a@127.0.0.1:65535", id).unwrap().port,
            65535
        );
        let ipv6 = temporary_profile("a@[2001:db8::1]:2222", id).unwrap();
        assert_eq!(ipv6.host, "2001:db8::1");
        assert_eq!(ipv6.address(), "[2001:db8::1]:2222");
        assert_eq!(
            ipv6,
            temporary_profile("ssh -p 2222 a@2001:db8::1", id).unwrap()
        );
        assert_ne!(
            direct.id,
            temporary_profile("Alice@lab.example:2222", Id::new_v4())
                .unwrap()
                .id
        );
    }

    #[test]
    fn unsafe_or_ambiguous_input_never_becomes_a_destination() {
        for query in [
            "",
            "host",
            "@host",
            "user@",
            "u@h@h",
            "u:p@host",
            "ssh://u@host",
            "u@h:",
            "u@h:0",
            "u@h:65536",
            "u@h:+22",
            "u@h:22:33",
            "u@[bad]",
            "u@[::1]suffix",
            "u@-host",
            "-p@host",
            "u@bad..example",
            "u@h/file",
            "ssh -p 0 u@h",
            "ssh -p 22 u@h:22",
            "ssh -o option u@h",
            "ssh -i key u@h",
            "u@host extra",
            "u@h;exit",
            "user@h\n",
            "u@h\0",
            "a@$(id)",
            "u@h|id",
        ] {
            assert!(
                temporary_profile(query, Id::new_v4()).is_none(),
                "{query:?}"
            );
        }
    }

    #[test]
    fn duplicate_labels_follow_tab_uuid_and_never_alias_saved_actions() {
        let a = Id::new_v4();
        let b = Id::new_v4();
        let make = |target| Entry {
            target,
            label: "same".into(),
            detail: "same".into(),
        };
        let mut rows = vec![
            make(Target::Tab(a)),
            make(Target::Tab(b)),
            make(Target::Saved(b)),
        ];
        assert_eq!(cursor(&rows, Some(Target::Tab(b))), Some(1));
        rows.swap(0, 1);
        assert_eq!(cursor(&rows, Some(Target::Tab(b))), Some(0));
        assert_eq!(cursor(&rows, Some(Target::Saved(b))), Some(2));
        assert_eq!(cursor(&[], Some(Target::Tab(b))), None);
        assert!(matches_text("Production Host", "host prod"));
        assert!(!matches_text("Production Host", "host test"));
    }
}
