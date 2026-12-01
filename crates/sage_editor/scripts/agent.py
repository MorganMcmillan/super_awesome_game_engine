# The editor's screen, part 6: the Agent dock. The engine is for people and
# AI agents alike, and they share one set of doors: an agent does what a
# person does by running the editor's named commands (commands.py), and its
# changes are ordinary undo steps.
#
# No agent connects yet (MCP comes later), so the dock is the place one will
# talk: a conversation kept by the session (`editor.agent_post`, read by a
# connection when there is one), what agents may change, and the commands
# they can call. A message that starts with "/" runs a command now, for
# people too: "/play", "/3d", "/frame all". Parts share one namespace.

agent_state = {"seen": 0, "empty": None}
AGENT_NAMES = {"you": "You", "editor": "Editor"}

ag = agent_panel
ag_head = ui.add(T.Row, ag, gap=3)
agent_dot = ui.add(ui.Panel, ag_head, width=6, height=6, radius=3.0, fill=0x8C9097FF)
agent_title = ui.add(T.Body, ag_head, text="No agent connected")
ui.add(T.Spacer, ag_head)
agent_connect = button(
    ag_head,
    "Connect",
    lambda: say("Agents will connect over MCP, which is not built yet. Until then, / runs a command here."),
    T.Tool,
    fixed=True,
    width=36,
)
ui.tooltip(agent_connect, "Connect an AI agent (MCP, coming later)")
ui.add(T.Muted, ag, text="Agents use the same commands you do. Each change they make is one undo step.", wrap=True, width=fill())

# What an agent may change: project settings, so they stay with the project.
PERMS = [
    ("agent_scene", "May Edit the Scene", "on"),
    ("agent_scripts", "May Edit Scripts", "off"),
    ("agent_confirm", "Ask Before Each Change", "on"),
]
_perm_root, _perm_body = ui.details(ag, "Permissions", open=False, width=fill())
for _key, _label, _default in PERMS:
    _t = ui.toggle(_perm_body, text=_label, on=editor.setting(_key, _default) == "on")
    fixed_toggle[_t.sid] = (lambda k: lambda on: editor.set_setting(k, "on" if on else "off"))(_key)
    handles[("perm", _key)] = _t

transcript = ui.scroll(ag, direction=COLUMN, gap=3, width=fill(), height=fill())

# A change an agent asked for, waiting for a person to allow it.
approval = ui.add(T.Card, ag, display=False)
approval_text = ui.add(T.Para, approval, text="", wrap=True)
_approval_row = ui.add(T.Row, approval, gap=3)
approve_button = button(_approval_row, "Allow", lambda: decide(True), T.Primary, fixed=True, width=36)
deny_button = button(_approval_row, "Deny", lambda: decide(False), T.Secondary, fixed=True, width=36)

# Quick starts: each fills the box and sends it.
agent_chips = ui.add(T.Row, ag, gap=2, wrap_flow=2)
composer_row = ui.add(T.Row, ag, gap=2)
composer = ui.text_input(composer_row, "", placeholder="Ask an agent, or /command", prefab=T.Field, width=fill())
send_button = button(composer_row, "Send", lambda: agent_send(), T.Primary, fixed=True, width=30)
fixed_submit[composer.sid] = lambda: agent_send()

# The commands agents can call are listed in the output on request: the
# list is long, and every widget costs time each tick even when hidden.
ag_tools = ui.add(T.Row, ag, gap=3)
ui.add(T.Muted, ag_tools, text="%d commands agents can call" % len(cmds), width=fill())
handles[("agent_tools",)] = button(
    ag_tools, "List Them", lambda: (list_commands(False), show_output(True)), T.Pill, fixed=True
)


def agent_status():
    return "Agent: none connected"


def agent_bubble(author, text):
    """One message: who, then what, in a bubble (yours are lit)."""
    mine = author == "you"
    ui.add(T.Muted, transcript, text=AGENT_NAMES.get(author, author), align_self="end" if mine else "start")
    b = ui.add(T.Bubble, transcript, text=text, wrap=True, width=fill(), padding=(4, 3, 4, 3))
    if mine:
        b.set(Paint(0x5A3A14FF, 0xF28C28FF, 1.0, 0xF28C28FF))
    elif author == "editor":
        b.set(Paint(0x26282CFF, 0x45484EFF, 1.0, 0xF28C28FF))
    return b


def show_empty():
    if agent_state["empty"] is None:
        agent_state["empty"] = ui.add(
            T.Muted,
            transcript,
            text="Ask an agent to build or explain something here. Type / and a command to run it now, like /play or /3d.",
            wrap=True,
            width=fill(),
        )


def agent_tick():
    """Shows messages the conversation got since the last tick (from this
    dock now, from an agent connection later)."""
    new = editor.agent_messages(agent_state["seen"])
    if not new:
        return
    if agent_state["empty"] is not None:
        agent_state["empty"].destruct()
        agent_state["empty"] = None
    for author, text in new:
        agent_bubble(author, text)
    agent_state["seen"] += len(new)
    s = transcript.get(Scroll).copy()
    s.offset = 1e9  # follow the newest message
    transcript.set(s)


every_tick.append(agent_tick)


def agent_send(text=None):
    text = (text_of(composer) if text is None else text).strip()
    if not text:
        return
    composer.set(Label(world.intern("")))
    editor.agent_post("you", text)
    if text.startswith("/"):
        found = cmds.search(text[1:], 1)
        if not found:
            editor.agent_post("editor", "No command matches %r. Help > List Every Command shows them all." % text[1:])
            return
        c = found[0][0]
        said = status_note[0]
        run_command(c.id, "agent")
        result = status_note[0] if status_note[0] != said else ""
        key = " (also %s)" % c.shortcut if c.shortcut else ""
        editor.agent_post("editor", "Ran %s%s.%s" % (c.title, key, " " + result if result else ""))
    else:
        editor.agent_post(
            "editor",
            "No agent is connected yet, so this waits here for one. Meanwhile, / runs a command: try /play.",
        )


for _chip in ("/play", "/3d", "/frame all", "/add entity"):
    _b = button(agent_chips, _chip, (lambda t: lambda: agent_send(t))(_chip), T.Pill, fixed=True)
    handles[("agent_chip", _chip)] = _b


# What each permission covers: commands that change the scene, and commands
# that change the scripts. The rest (views, play, finding things) are free.
PERM_DEFAULTS = {k: d for k, _, d in PERMS}
NEEDS = {
    "agent_scene": {"add_entity", "copy_entity", "delete_entity", "undo", "redo", "snap", "save"},
    "agent_scripts": {"new_system", "block_up", "block_down", "delete_block", "note", "else", "reload"},
}
WORDS = {"agent_scene": "edit the scene", "agent_scripts": "edit scripts"}
waiting = []  # [(agent, command id)] waiting for Allow or Deny


def allowed(key):
    return editor.setting(key, PERM_DEFAULTS[key]) == "on"


def agent_command(agent, id):
    """Runs command `id` for the agent called `agent`: the one door an agent
    connection (MCP, later) uses, so every agent action is a named command
    and checked against the permissions. Returns "ran", "asked" (waiting for
    a person), "refused" or "unknown"."""
    try:
        c = cmds.get(id)
    except KeyError:
        editor.agent_post("editor", "%s asked for %r, which is not a command." % (agent, id))
        return "unknown"
    need = next((k for k, ids in NEEDS.items() if id in ids), None)
    if need is not None and not allowed(need):
        editor.agent_post("editor", "%s may not %s, so %s was refused. Permissions can change that." % (agent, WORDS[need], c.title))
        return "refused"
    if need is not None and allowed("agent_confirm"):
        waiting.append((agent, id))
        show_waiting()
        editor.agent_post(agent, "I would like to run %s." % c.title)
        return "asked"
    run_command(id, "agent")
    editor.agent_post("editor", "%s ran %s." % (agent, c.title))
    return "ran"


def show_waiting():
    approval.set(Display(0 if waiting else 1))
    if waiting:
        agent, id = waiting[0]
        set_text(approval_text, "%s wants to run %s." % (agent, cmds.get(id).title))


def decide(allow):
    if not waiting:
        return
    agent, id = waiting.pop(0)
    title = cmds.get(id).title
    if allow:
        run_command(id, "agent")
    editor.agent_post("editor", ("You allowed %s: %s ran." if allow else "You denied %s: %s did not run.") % (agent, title))
    show_waiting()


def open_agent(prefill=""):
    ui.select_tab(right_tabs, 1)
    if prefill:
        composer.set(Label(world.intern(prefill)))
    set_focus(composer)


def clear_agent():
    editor.agent_clear()
    agent_state["seen"] = 0
    clear(transcript)
    agent_state["empty"] = None
    show_empty()


show_empty()
