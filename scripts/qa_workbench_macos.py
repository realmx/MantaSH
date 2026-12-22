#!/usr/bin/env python3
"""Input-free layout checks in a hidden, isolated MantaSH debug process on macOS."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from qa_overview_layout_macos import Driver, fixture
from qa_tabs_macos import TabAcceptance


def draw(driver):
    """Settle both GPUI measurement and the following dependent layout pass."""
    driver.action("draw")
    driver.action("draw")
    return driver.action("snapshot")


def tab(state):
    return state["tabs"][state["active_tab"]]


def terminal_width(state):
    current = tab(state)
    return current["panes"][current["active_pane"]]["terminal"]["geometry"]["width"]


def check_icon_slots(controls, minimum=24):
    """Check actual hit areas, not the drawn glyphs or translated label lengths."""
    for box in controls:
        assert minimum - 1 <= box["width"] <= 33, box
        assert abs(box["width"] - box["height"]) <= 1, box
    assert max(c["width"] for c in controls) - min(c["width"] for c in controls) <= 1, controls


def check_header_icons(state):
    controls = state["header"]["controls"]
    check_icon_slots([rect for key, rect in controls.items() if key != "app-mark"], 30)
    assert controls["quick-jump"]["x"] < controls["connections"]["x"]


def check_focus(driver):
    driver.action("toggle_terminal_focus")
    assert not tab(draw(driver))["terminal_only"], "single local shell cannot be enlarged"
    driver.action("split", vertical=False)
    initial = draw(driver)
    assert TabAcceptance.geometry_valid(initial), initial["header"]
    check_header_icons(initial)
    assert len(tab(initial)["panes"]) == 2 and terminal_width(initial) > 0
    owners = [p["owner"] for p in tab(initial)["panes"]]
    driver.action("toggle_terminal_focus")
    focused = draw(driver)
    assert tab(focused)["terminal_only"] and terminal_width(focused) > 1.8 * terminal_width(initial)
    driver.action("focus_pane", index=0)
    switched = draw(driver)
    assert tab(switched)["active_pane"] == 0 and tab(switched)["terminal_only"]
    assert abs(terminal_width(switched) - terminal_width(focused)) < 1
    driver.action("settings")
    driver.action("toggle_terminal_focus")
    assert tab(driver.draw_dialog())["terminal_only"], "modal must own focus"
    driver.action("dismiss")
    driver.action("local")
    assert not tab(draw(driver))["terminal_only"], "zoom leaked to another tab"
    driver.action("tab", index=0)
    assert tab(draw(driver))["terminal_only"]
    driver.action("toggle_terminal_focus")
    restored = draw(driver)
    assert not tab(restored)["terminal_only"]
    assert abs(terminal_width(restored) - terminal_width(initial)) < 2
    assert tab(restored)["layout"] == tab(initial)["layout"]
    assert [p["owner"] for p in tab(restored)["panes"]] == owners
    print("PASS: local focus, modal guard, tab isolation and exact split restoration", flush=True)


def check_native_window(driver):
    """Read native routing and apply the production geometry command to this hidden window."""
    state = draw(driver)
    routing = state["titlebar_routing"]
    assert routing["installed"] and routing["movable"] and routing["regions"]
    assert all(r["attached"] and r["passes_input"] for r in routing["regions"])
    assert state["system_window_menu"]["registered"], "missing native window menu"
    assert "quick-jump" in state["header"]["controls"]
    info = state["window_info"]
    original = info["frame"]
    assert info["positioning"]
    preset = "compact" if original["width"] > 1000 else "standard"
    driver.action("window_control", command={"kind": preset})
    resized = driver.wait(lambda s:s["window_change"] is None and
                          s["window_info"]["frame"]["width"] != original["width"], "native resize")
    assert tab(resized)["id"] == tab(state)["id"]
    driver.action("window_control", command={"kind":"restore"})
    driver.wait(lambda s:s["window_change"] is None and all(
        abs(s["window_info"]["frame"][field] - value) <= 1 for field,value in original.items()), "native restore")
    print("PASS: native menu registration, titlebar regions, window resize and restore", flush=True)


def check_labels(driver):
    """No keystrokes: real pane focus, display text and scoped metadata events."""
    driver.action("focus_pane", index=0)
    before = tab(draw(driver))
    assert len(before["panes"]) == 2
    driver.action("tab_metadata_fixture", index=0, running=False)
    assert tab(draw(driver))["title"] == "native-app"
    driver.action("tab_metadata_fixture", index=1, running=True)
    assert tab(draw(driver))["title"] == "native-app", "inactive split renamed the active tab"
    driver.action("focus_pane", index=1)
    assert tab(draw(driver))["title"] == "vim · 项目"
    driver.action("tab_metadata_fixture", index=1, running=False)
    after = tab(draw(driver))
    assert after["title"] == "项目" and after["id"] == before["id"]
    assert [p["owner"] for p in after["panes"]] == [p["owner"] for p in before["panes"]]
    driver.action("quick_jump")
    view = driver.draw_dialog()
    assert view["modal"] == "quick_jump" and view["dialog_frame_bounds"]["width"] <= view["width"]
    driver.action("dismiss")
    assert tab(draw(driver))["title"] == "项目"
    print("PASS: GPUI focused labels, background guard, title isolation, native jump", flush=True)


def check_library(driver):
    csv = "name,host,port,username,password\n" + "".join(
        f"test-{i:02},127.0.0.1,22,fixture,\n" for i in range(12))
    driver.action("import", text=csv)
    driver.action("confirm_import")
    driver.wait(lambda s: s["profiles"] == 12 and not s["modal"], "isolated metadata commit")
    driver.action("sidebar")
    draw(driver)
    library = driver.draw_dialog()["connection_library"]
    assert len(library["visible"]) == 12 and not library["multi"]
    toolbar = library["toolbar"]
    assert len(toolbar) == 4 and toolbar[-1] == library["add_bounds"], toolbar
    check_icon_slots(toolbar[1:])
    assert all(a["x"] + a["width"] <= b["x"] for a, b in zip(toolbar, toolbar[1:])), toolbar
    assert library["selected"] == library["visible"][0]
    assert abs(library["bounds"]["width"] - 614) < 1, library["bounds"]
    assert library["rows"] and all(abs(r["bounds"]["width"] - 614) < 1 for r in library["rows"])
    driver.action("connection_select", index=0, shift=False, additive=False)
    assert len(draw(driver)["connection_library"]["multi"]) == 1
    driver.action("connection_query", query="test-11")
    filtered = draw(driver)["connection_library"]
    assert filtered["visible"] == [filtered["selected"]] and not filtered["multi"]
    assert filtered["toolbar"] == toolbar, "filter changed toolbar positions"
    driver.action("connection_query", query="no-match")
    empty = draw(driver)["connection_library"]
    assert not empty["visible"] and not empty["multi"] and not empty["selected"]
    driver.action("dismiss")
    print("PASS: connection list geometry, filtering and explicit selection isolation", flush=True)


def check_layout(driver):
    driver.action("overview_fixture", samples=fixture(), with_files=True)
    for width, height, panel, ui, english, night in [
        (1280, 800, 280, 14, False, False), (960, 640, 480, 18, True, True),
        (960, 640, 280, 18, False, True), (1440, 900, 320, 12, True, False),
    ]:
        driver.action("resize", width=width, height=height)
        driver.wait(lambda s: s["width"] == width and s["height"] == height, "viewport resize")
        driver.action("theme", night=night)
        driver.action("language", english=english)
        driver.action("font_sizes", ui=ui, terminal=12)
        driver.action("panel_width", width=panel)
        driver.draw()
        state = driver.draw()
        items = state["header"]["session_controls"]
        assert len(items) == 10 and items[0]["width"] > 0, items
        check_header_icons(state)
        # Lock, files, history, system and focus stay square; status and encoding stay legible.
        check_icon_slots([items[i] for i in (3, 5, 6, 7, 9)], 30)
        assert items[1]["width"] > items[3]["width"] and items[4]["width"] > items[3]["width"], items
        assert all(a["x"] + a["width"] <= b["x"] + 1 for a, b in zip(items, items[1:])), items
        assert all(b["width"] > 0 and b["x"] + b["width"] <= width - panel + 1 for b in items), items
        assert "split-right" not in state["header"]["controls"]
        bounds = state["overview"]["bounds"]
        assert set(bounds) == {"cpu", "memory", "network", "disk"}
        assert all(abs(box["width"] - panel) <= 1 and box["height"] > 0 for box in bounds.values()), bounds
        check_files(driver, state)
        driver.action("settings")
        driver.draw_dialog()
        frame = driver.draw_dialog()["dialog_frame_bounds"]
        assert frame["height"] <= height - 47 and frame["width"] <= width - 31, frame
        driver.action("dismiss")
        print(f"PASS: {width}x{height}, {ui}px, panel {panel}px, identity {items[0]['width']:.0f}px", flush=True)


def check_files(driver, base):
    """Exercise production row guards with fixed offline entries, not a transport."""
    before = tab(base)["panes"][0]
    target = dict(session=before["owner"], attempt=before["attempt"], request=before["file_request"])
    filename = "/README.md"
    driver.action("file_row", path=filename, **target)
    selected = tab(draw(driver))["panes"][0]
    assert selected["file_selection"] == [filename]
    assert selected["file_list_bounds"] == before["file_list_bounds"]
    assert selected["file_input_bounds"]["width"] >= 79
    driver.action("toggle_terminal_focus")
    focused = draw(driver)
    assert tab(focused)["terminal_only"] and not tab(focused)["files_visible"] and not focused["tool_width"]
    driver.action("file_row", path="/config", **target)
    driver.action("toggle_terminal_focus")
    restored = draw(driver)
    assert restored["tool_width"] == base["tool_width"] and tab(restored)["files_visible"]
    assert tab(restored)["panes"][0]["file_selection"] == [filename], "hidden row was actionable"
    driver.action("file_row", path="/config", **{**target, "request": target["attempt"]})
    assert tab(draw(driver))["panes"][0]["file_selection"] == [filename], "stale request was actionable"
    driver.action("clear_file_selection")
    cleared = tab(draw(driver))["panes"][0]
    assert not cleared["file_selection"] and not cleared["file_anchor"] and not cleared["file_lead"]
    assert cleared["file_list_focused"] and cleared["file_request"] == target["request"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="mantash-workbench-") as tmp:
        root = Path(tmp).resolve()
        env = {**os.environ, "MANTASH_QA_CONTROL": str(root / "command.json"),
               "MANTASH_DATA_DIR": str(root / "data"), "MANTASH_QA_BACKGROUND": "1",
               "MANTASH_QA_HIDDEN": "1"}
        with subprocess.Popen([str(args.binary.resolve())], env=env, cwd=root) as process:
            driver = Driver(root, process)
            try:
                driver.wait(lambda s: len(s["tabs"]) == 1, "isolated startup")
                check_focus(driver)
                check_labels(driver)
                check_native_window(driver)
                check_library(driver)
                check_layout(driver)
            finally:
                if process.poll() is None:
                    driver.send("quit")
                    try:
                        process.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        process.terminate()
                        raise
            assert process.returncode == 0, process.returncode


if __name__ == "__main__":
    main()
