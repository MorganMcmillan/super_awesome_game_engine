# The editor's screen, part 4: the status line, outliner, inspector and code
# tab, rebuilt when the document changes. Parts share one namespace.

import provenance

# ---- rebuilding the views -------------------------------------------------------------------
ACCENT, DANGER, PAPER = 0xF28C28FF, 0xD8453CFF, 0xF3EBE2FF
# The three modes, each with its own words and its own outline (a filled
# badge, an outlined one, a plain one), so the mode never rests on color.
MODES = {
    "edit": ("Editing", Paint(0x3A3D42FF, 0x5A5E66FF, 1.0, PAPER), "Click to select. Drag to move."),
    "play": ("Playing", Paint(ACCENT, ACCENT, 1.0, 0x1A1109FF), "The game is running: this is the live world. Stop to edit."),
    "hold": ("Paused", Paint(0x3A3D42FF, ACCENT, 2.0, PAPER), "The game is held at this tick. Step advances it; Stop to edit."),
}
# Entity colors in the hierarchy match the scene view's (viewport.rs).
BODY_COLORS = [0x8A9BB5FF, 0xB59A7AFF, 0x7FB09AFF, 0xA98FBCFF, 0xC0A75FFF, 0x7AA7C0FF]


def mode():
    if not editor.playing():
        return "edit"
    return "hold" if editor.paused() else "play"


def build_status():
    word, paint, hint = MODES[mode()]
    mode_badge.set(paint)
    mode_badge.set(TextStyle(0x1A1109FF if mode() == "play" else 0xDDDEE0FF, 1.0, 0))
    set_text(mode_badge, word)
    fitted(scene_hint, hint, 60)
    set_text(status_tick, "Tick %d" % editor.tick() if editor.playing() else "")
    set_text(status_saved, "Unsaved changes" if editor.dirty() else "Saved")
    set_text(status_agent, agent_status())
    err = editor.error()
    note = status_note[0] or editor.log()
    if err:
        note = "Error: " + err.split("\n")[-1]
        output_line("Error: " + err)
    elif note and not status_note[0]:
        output_line(note)
    fitted(status, note or "Ready", 110)
    set_icon(play_icon, "stop" if editor.playing() else "play", "#1a1109")
    set_icon(pause_icon, "play" if editor.paused() else "pause")
    ui.tooltip(b_play, "Stop (F5)" if editor.playing() else "Play (F5)")
    ui.tooltip(b_pause, "Resume (F7)" if editor.paused() else "Pause (F7)")
    show_dimension()


def entity_row(parent, sid, depth, label, selected, runtime=False):
    """A hierarchy row: the entity's color, then its name; lit when selected."""
    row = ui.add(T.Tab, parent, text="", width=fill(), height=11, direction=ROW, align=CENTER, gap=3, padding=(3 + 7 * depth, 0, 2, 0))
    chip = ui.add(ui.Panel, row, width=5, height=5, fill=BODY_COLORS[sid % len(BODY_COLORS)], radius=1.0)
    name = ui.add(T.Muted if runtime else T.Body, row, text="")
    fitted(name, label + (" (runtime)" if runtime else ""), 22 - 2 * depth)
    row.set(Toggle(1 if selected else 0))
    return row


def build_outliner():
    clear(outliner)
    for key in [k for k in handles if k[0] == "row"]:
        del handles[key]
    sel = editor.selection()
    for sid, depth, label in editor.outliner():
        row = entity_row(outliner, sid, depth, label, sid == sel)
        handles[("row", sid)] = row
        on_toggle[row.sid] = (lambda s: lambda on: (editor.select(s), view_dirty.__setitem__(0, True)))(sid)
    # What the running game made: listed, marked, and not authored.
    spawned = editor.runtime_only()
    live_view["spawned"] = tuple(sid for sid, _, _ in spawned)
    if spawned:
        ui.add(T.Muted, outliner, text="Made by the game (gone on Stop):", wrap=True, width=fill())
        for sid, depth, label in spawned:
            entity_row(outliner, sid, depth, label, False, runtime=True)
    build_files()


def build_files():
    """The FileSystem dock: the project's scripts and its scene. A script
    opens in Code; the scene opens the Scene tab."""
    clear(files)
    ui.add(T.Muted, files, text="res://")
    for n in editor.sources():
        b = button(files, "  %s.py" % n, (lambda n: lambda: (code_state.update(name=n, synced=None), show_tab(1)))(n), T.Tab, height=11)
        ui.tooltip(b, "Open %s.py in Code" % n)
    b = button(files, "  scene.sage", lambda: show_tab(0), T.Tab, height=11)
    ui.tooltip(b, "The authored scene: open it in Scene")


# The inspector while the game runs: each field's value and "authored" texts,
# refreshed in place by `live_tick`.
live_view = {"rows": {}, "gone": False, "spawned": ()}
_prov = {"key": None, "tab": {}, "conflicts": []}


def provenance_table():
    """Who reads and writes what, worked out again only when a script changed."""
    sources = {n: editor.source(n) for n in editor.sources()}
    key = tuple(sorted(sources.items()))
    if key != _prov["key"]:
        tab = provenance.table(sources)
        _prov.update(key=key, tab=tab, conflicts=provenance.conflicts(tab))
    return _prov["tab"]


def field_provenance(card, label, cname, fname):
    """Says where a value comes from, under its row: the systems that write
    it (so it will change when the game runs), and in the tooltip who reads
    it. Two writers in one phase is called out: which wins is decided by
    their order."""
    who = provenance.of_field(provenance_table(), cname, fname)
    full = provenance.sentence(who)
    if not full:
        return
    ui.tooltip(label, full)
    clash = [c for c in _prov["conflicts"] if c["component"] == cname and c["field"] == fname]
    if clash:
        text = "Two writers in %s: %s. Their order decides." % (clash[0]["phase"] or "the default phase", ", ".join(clash[0]["systems"]))
        line = ui.add(T.Para, card, text=text, color=DANGER, wrap=True, width=fill())
    elif who["write"] or who["unknown"]:
        text = "Written by " + ", ".join(who["write"]) if who["write"] else "Maybe written by " + ", ".join(who["unknown"])
        line = fitted(ui.add(T.Muted, card, text=""), text, 34)
        ui.tooltip(line, full)
    else:
        return
    handles[("provenance", cname, fname)] = line


def short_name(path):
    return path.split(".")[-1].split("::")[-1]


def build_inspector():
    clear(inspector)
    for key in [k for k in handles if k[0] in ("field", "provenance", "keep", "live")]:
        del handles[key]
    live_view["rows"] = {}
    info = editor.inspect()
    if info is None:
        ui.add(T.Muted, inspector, text="Nothing selected")
        return
    if editor.playing():
        build_live_inspector(info)
        return
    sid, name, components, tags = info
    head = ui.add(T.Row, inspector, gap=3)
    ui.add(ui.Panel, head, width=7, height=7, fill=BODY_COLORS[sid % len(BODY_COLORS)], radius=1.5)
    field = ui.text_input(head, name, placeholder="Name", prefab=T.Field, width=fill())
    ui.add(T.Muted, head, text="#%d" % sid)
    on_submit[field.sid] = guarded(lambda: editor.rename(sid, text_of(field)))
    for path, cname, fields in components:
        card = ui.add(T.Card, inspector)
        head = ui.add(T.Row, card, justify=ui.SPACE_BETWEEN)
        ui.add(T.Heading, head, text=cname)
        remove = button(head, "x", guarded((lambda p: lambda: editor.remove_component(sid, p))(path)), T.Tool, width=11)
        ui.tooltip(remove, "Remove %s from this entity" % cname)
        for fname, kind, text in fields:
            row = ui.add(T.Row, card, gap=3)
            label = ui.add(T.Muted, row, text=fname, width=36)
            if kind == "bool":
                t = ui.toggle(row, on=(text == "true"))
                on_toggle[t.sid] = guarded((lambda p, f: lambda on: editor.set_field(sid, p, f, "true" if on else "false"))(path, fname))
            else:
                try:
                    value = float(text)
                except ValueError:
                    value = 0.0
                step = 0.0 if kind in ("f32", "f64") else 1.0
                n = ui.number(row, value, step=step, prefab=T.Field, width=fill())
                handles[("field", short_name(path), fname)] = n
                if kind in ("f32", "f64"):
                    on_change[n.sid] = guarded((lambda p, f: lambda v: editor.set_field(sid, p, f, repr(round(v, 4))))(path, fname))
                else:
                    on_change[n.sid] = guarded((lambda p, f: lambda v: editor.set_field(sid, p, f, str(int(v))))(path, fname))
            field_provenance(card, label, cname, fname)
    for tag in tags:
        row = ui.add(T.Row, inspector, justify=ui.SPACE_BETWEEN)
        ui.add(T.Chip, row, text=short_name(tag), width=fill())
        remove = button(row, "x", guarded((lambda p: lambda: editor.remove_component(sid, p))(tag)), T.Tool, width=11)
        ui.tooltip(remove, "Remove %s from this entity" % short_name(tag))
    options = editor.addable()
    if options:
        sel = ui.select(inspector, ["Add Component..."] + [n for _, n in options], width=fill())
        on_select[sel.sid] = guarded(lambda i: editor.add_component(sid, options[i - 1][0]) if i > 0 else None)


def build_live_inspector(authored_info):
    """The inspector while the game runs. The values are the running
    world's, read-only, with what was authored beside any that differ. All
    of it is thrown away on Stop, except a value kept with Keep, which
    becomes the authored one (an edit like any other: Undo takes it back)."""
    sid, name, components, _ = authored_info
    authored = {(path, fname): text for path, _, fields in components for fname, _, text in fields}
    banner = ui.add(T.Badge, inspector, text="Running: live values")
    banner.set(MODES["play"][1])
    ui.add(T.Muted, inspector, text="Stop throws these away. Keep makes one the authored value.", wrap=True, width=fill())
    ui.add(T.Muted, inspector, text="Entity #%d  %s" % (sid, name))
    live = editor.inspect_live()
    live_view["gone"] = live is None
    if live is None:
        ui.add(T.Para, inspector, text="The game destroyed this entity. It is back when you stop.", wrap=True, width=fill())
        return
    for path, cname, fields in live[2]:
        card = ui.add(T.Card, inspector)
        ui.add(T.Heading, card, text=cname)
        for fname, _, text in fields:
            row = ui.add(T.Row, card, gap=3)
            label = ui.add(T.Muted, row, text=fname, width=36)
            value = ui.add(T.Chip, row, text=text, width=fill())
            was_text = authored.get((path, fname))
            if was_text is None:
                # The game added this component: there is nothing authored to keep it into.
                ui.add(T.Muted, card, text="Added by the game")
                continue
            keep = button(row, "Keep", guarded((lambda p, f: lambda: editor.keep(sid, p, f))(path, fname)), width=28)
            ui.tooltip(keep, "Make this the authored value of %s.%s" % (cname, fname))
            was = ui.add(T.Muted, card, text="" if text == was_text else "authored " + was_text)
            live_view["rows"][(path, fname)] = (value, was, was_text)
            handles[("live", short_name(path), fname)] = value
            handles[("keep", short_name(path), fname)] = keep
            field_provenance(card, label, cname, fname)


def build_code():
    names = editor.sources()
    if code_state["name"] not in names:
        code_state["name"] = names[0] if names else None
        code_state["synced"] = None
    clear(code_names)
    for n in names:
        b = button(code_names, n, (lambda n: lambda: (code_state.update(name=n, synced=None), view_dirty.__setitem__(0, True)))(n), width=60)
    name = code_state["name"]
    if name is not None:
        source = editor.source(name)
        # Refill the text only when the source changed under it (a block edit,
        # a reload); never while the person is typing.
        if code_state["synced"] != source:
            code_area.set(Label(world.intern(source)))
            code_state["synced"] = source
    err = editor.error()
    set_text(code_error, ("Error: " + err) if err else ("Reloaded OK" if not editor.stale() else "Changes not applied"))
