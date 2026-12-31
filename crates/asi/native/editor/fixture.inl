// Standalone DX9 fixture. The test owns its fields and has no live game client.
namespace {
std::string captured;
int calls = 0;
int buttonSeen = -1;
void __fastcall captureDialog(void *owner, void *, char button) {
    buttonSeen = button;
    if (submitting && get<int>(owner, 44) == 1)
        captured = getText(get<void *>(owner, 36), nullptr);
    ++calls;
}
void __fastcall captureDirect(void *owner, void *) {
    captured = selectField(256, nullptr, owner).value();
    ++calls;
}
void __fastcall captureSubmit(void *owner, void *) {
    // A client may read once to validate, then read again to send.
    auto box = get<void *>(owner, 8);
    auto first = std::string(getText(box, nullptr));
    captured = getText(box, nullptr);
    if (first != captured)
        captured.clear();
    ++calls;
}
} // namespace
namespace {
std::string roomPainted, roomSent, roomValue;
unsigned roomSends = 0;
void __fastcall mockRoomMeasure(room::Plain *row, void *) { row->width = 210; }
float __fastcall mockInlineMeasure(room::InlineText *item, void *) { return item->width = 211; }
float __fastcall mockInlineDraw(room::InlineText *item, void *, float *) {
    roomPainted.assign(item->text.data(), item->text.length);
    return item->width;
}
float nextChildX;
void __fastcall mockComposite(room::Plain *row, void *, float *pos) {
    auto children = static_cast<void **>(row->begin);
    nextChildX = pos[0] + room::presentInline(static_cast<room::InlineText *>(children[0]), nullptr, pos);
}
void __fastcall mockRoomDraw(room::Plain *row, void *, float *) {
    roomPainted.assign(row->text.data(), row->text.length);
}
room::Text *__fastcall mockRoomAssign(room::Text *value, void *, const char *s, unsigned len) {
    roomValue.assign(s, len);
    *value = room::Text::view(roomValue.c_str(), len);
    return value;
}
unsigned char roomRoute = 0;
void __cdecl mockRoomSend(unsigned char route) {
    ++roomSends;
    roomRoute = route;
    roomSent = roomValue;
}
bool checkRoomEdit(room::Text &editor, const Field &field, const std::string &source) {
    const std::string translation = "Где аэропорт?";
    draft.field = field;
    draft.source = source;
    draft.translated = translation;
    draft.state = DraftState::Ready;
    draft.epoch = translation_epoch();
    auto requestEdit = [&] {
        room::expected = source;
        room::edit = translation;
        room::editEpoch = draft.epoch;
    };
    requestEdit();
    room::finishEdit(&editor); // No widget event for this frame.
    if (draft.state != DraftState::Ready || !room::edit.empty())
        return false;
    requestEdit();
    room::editAttempted = true;
    room::finishEdit(&editor); // Host refused to replace the buffer.
    if (draft.state != DraftState::Ready)
        return false;
    auto old = editor;
    editor = room::Text::view(translation.c_str(), unsigned(translation.size()));
    requestEdit();
    room::editAttempted = true;
    ++room::editEpoch;
    room::finishEdit(&editor); // Settings changed during the click.
    if (draft.state != DraftState::Ready)
        return false;
    requestEdit();
    room::editAttempted = true;
    room::finishEdit(&editor);
    bool ok = draft.state == DraftState::UseField && field.value() == translation && room::edit.empty();
    editor = old;
    clear();
    return ok;
}
int checkRoom(const Frame &frame) {
    const std::string source = "Where is the airport?";
    room::Plain row{};
    row.text = room::Text::view(source.c_str(), unsigned(source.size()));
    row.color = 0xffffffff;
    row.width = 19;
    void *table[] = {nullptr, nullptr, nullptr};
    row.type = table;
    room::draw = reinterpret_cast<room::Draw>(mockRoomDraw);
    room::measure = reinterpret_cast<room::Measure>(mockRoomMeasure);
    float pos[] = {-1, -1};
    room::present(&row, nullptr, pos);
    if (roomPainted == source)
        return 0;
    if (roomPainted.find("аэропорт") == std::string::npos || row.width != 19 ||
        row.text.data() != source.c_str())
        return -__LINE__;
    row.end = &row;
    room::present(&row, nullptr, pos);
    if (roomPainted != source)
        return -__LINE__;
    room::inlineDraw = reinterpret_cast<room::InlineDraw>(mockInlineDraw);
    room::inlineMeasure = reinterpret_cast<room::InlineMeasure>(mockInlineMeasure);
    void *childTable[] = {nullptr, room::inlineEntry, reinterpret_cast<void *>(room::inlineMeasure)};
    room::InlineText item{childTable, row.color, row.text, 19};
    int control = 42;
    void *children[] = {&item, &control};
    row.begin = children;
    row.end = row.limit = children + 2;
    room::draw = reinterpret_cast<room::Draw>(mockComposite);
    room::present(&row, nullptr, pos);
    if (roomPainted.find("аэропорт") == std::string::npos || nextChildX != pos[0] + 211 ||
        item.width != 19 || item.text.data() != source.c_str() || children[1] != &control || control != 42)
        return -__LINE__;
    if (room::presentInline(&item, nullptr, pos) != 19 || roomPainted != source)
        return -__LINE__;
    childTable[2] = nullptr;
    room::present(&row, nullptr, pos);
    if (roomPainted != source || nextChildX != pos[0] + 19)
        return -__LINE__;
    room::inlineDraw = nullptr;
    room::inlineMeasure = nullptr;
    room::draw = nullptr;
    room::measure = nullptr;
    room::Text editor = row.text;
    room::editor = &editor;
    room::updated = GetTickCount64();
    room::assign = reinterpret_cast<room::Assign>(mockRoomAssign);
    room::submit = mockRoomSend;
    room::route = 1;
    Field field{&row, &editor, false, 1};
    clear();
    if (!checkRoomEdit(editor, field, source))
        return -__LINE__;
    draft.field = field;
    draft.source = source;
    draft.translated = testedTranslation;
    draft.mode = frame.mode;
    draft.page = frame.page;
    draft.state = DraftState::Waiting;
    submit(field, frame, source);
    if (roomSends)
        return -__LINE__;
    draft.state = DraftState::Ready;
    submit(field, frame, source + "!");
    if (roomSends)
        return -__LINE__;
    Frame enabled = frame;
    enabled.flags = 256;
    dispatchRoom(&enabled, field, 1, false);
    submit(field, frame, source);
    if (roomSends != 1 || roomRoute != 1 || roomSent != testedTranslation)
        return -__LINE__;
    auto prepare = [&](const std::string &value) {
        roomValue = value;
        editor = room::Text::view(roomValue.c_str(), unsigned(roomValue.size()));
        room::editor = &editor;
        room::updated = GetTickCount64();
        draft.field = field;
        draft.mode = enabled.mode;
        draft.page = enabled.page;
        draft.state = DraftState::Ready;
        draft.source = value;
        draft.translated = testedTranslation;
    };
    prepare(source);
    // Neither the system shortcut nor an ordinary Return selects original text.
    if (filterReturn(WM_SYSKEYDOWN, VK_RETURN, (1L << 29) | 1) ||
        filterReturn(WM_KEYDOWN, VK_RETURN, (1L << 29) | 1) ||
        routeKey(enabled, field, WM_KEYDOWN, 1, false) || forwardedOriginal)
        return -__LINE__;
    if (routeKey(enabled, field, WM_KEYDOWN, 1, true) || !forwardedOriginal ||
        filterReturn(WM_KEYDOWN, VK_RETURN, 1))
        return -__LINE__;
    dispatchRoom(&enabled, field, 0, originalRequested());
    if (!filterReturn(WM_KEYDOWN, VK_RETURN, (1L << 30) | 1))
        return -__LINE__;
    if (filterReturn(WM_KEYUP, VK_RETURN, 1L << 30) || forwardedOriginal ||
        roomSends != 2 || roomRoute != 0 || roomSent != source)
        return -__LINE__;
    prepare("Edited text 42");
    beginEdit();
    dispatchRoom(&enabled, field, 1, false);
    if (roomSends != 3 || roomRoute != 1 || roomSent != "Edited text 42")
        return -__LINE__;
    prepare("/room");
    dispatchRoom(&enabled, field, 0, false);
    if (roomSends != 4 || roomRoute != 0 || roomSent != "/room")
        return -__LINE__;
    prepare(source);
    beginEdit();
    --draft.epoch;
    dispatchRoom(&enabled, field, 1, false);
    bool pending = roomSends == 4 && draft.state == DraftState::Waiting && draft.enterUntil;
    clear();
    prepare("/b Hello");
    draft.body = 3;
    const auto longCommand = "/b " + std::string(320, 'a');
    draft.translated = longCommand;
    submit(field, frame, field.value());
    if (roomSends != 5 || roomSent != longCommand) return -__LINE__;
    clear();
    room::forget();
    room::submit = nullptr;
    room::assign = nullptr;
    return pending ? 1 : -__LINE__;
}
} // namespace
extern "C" int st_check_editor() {
    const auto previousHover = hoverAfter.load();
    const RECT rowBounds{10, 10, 90, 30};
    observeHoverInput(WM_MOUSEWHEEL, 0, 100);
    observeHoverInput(WM_KEYDOWN, VK_NEXT, 200);
    const bool stable = !hoverAllowed(true, true, {20, 20}, rowBounds, 300) &&
        hoverAllowed(true, true, {20, 20}, rowBounds, 380) &&
        !hoverAllowed(true, true, {20, 30}, rowBounds, 380) &&
        !hoverAllowed(false, true, {20, 20}, rowBounds, 380) &&
        !hoverAllowed(true, false, {20, 20}, rowBounds, 380);
    hoverAfter.store(previousHover);
    if (!stable) return -__LINE__;
    if (inputBase)
        return -__LINE__;
    static unsigned char owner[0x1500]{}, edit[512]{}, dialog[64]{};
    static void *box = edit;
    static const wchar_t *text = L"Где можно арендовать машину?";
    static int phase = 0;
    auto f = current();
    if (!f)
        return -__LINE__;
    if (phase == 3)
        return checkRoom(*f);
    if (!phase) {
        // Only change the fixture thread's input state. No physical key events.
        BYTE savedKeys[256]{}, keys[256]{};
        if (!GetKeyboardState(savedKeys)) return -__LINE__;
        keys[VK_RETURN] = keys[VK_MENU] = 0x80;
        bool shortcut = SetKeyboardState(keys) && !originalRequested();
        keys[VK_MENU] = 0;
        keys[VK_SHIFT] = keys[VK_LSHIFT] = 0x80;
        shortcut = shortcut && SetKeyboardState(keys) && !rightShiftHeld() && !originalRequested();
        keys[VK_LSHIFT] = 0;
        keys[VK_RSHIFT] = 0x80;
        shortcut = shortcut && SetKeyboardState(keys) && rightShiftHeld() && originalRequested();
        keys[VK_RETURN] = 0;
        shortcut = shortcut && SetKeyboardState(keys) && !originalRequested();
        if (!SetKeyboardState(savedKeys) || !shortcut) return -__LINE__;
        // The entire command remains native in a dialog. Chat uses just the
        // first word and separators as a literal prefix.
        for (auto line : {"/me waves", " /do open", "/sms 152 hello", "/sms hello 152",
                          "\t/login secret", "/sms", "/do /me", "/me 152 waves"})
            if (!command(line))
                return -__LINE__;
        if (command("Use /sms here"))
            return -__LINE__;
        for (auto line : {"/login private", " /REGISTER private", "/do", "/do  ", "/pay 7 200",
                          "/say /another", "/   hello", "/test\nbad"})
            if (draftBody(line, false) != std::string::npos) return -__LINE__;
        if (draftBody("/do Andrew was ...", true) != std::string::npos ||
            draftBody("/do Andrew was ...", false) != 4 ||
            draftBody("  /MiXeD   152 hello", false) != 11 ||
            draftBody("/任意 hello", false) != 8 ||
            draftBody("Use /sms here", false) != 0)
            return -__LINE__;
        owner[0x14e0] = 1;
        memcpy(owner + 8, &box, 4);
        memcpy(edit + 0x4d, &text, 4);
        memcpy(dialog + 36, &box, 4);
        dialog[40] = 1;
        for (int style : {0, 1, 2, 3, 4, 5}) {
            dialog[44] = static_cast<unsigned char>(style);
            if ((selectField(768, dialog, owner).edit != nullptr) != (style == 1))
                return -__LINE__;
        }
        dialog[44] = 1;
        if (selectField(256, dialog, owner).edit || !selectField(512, dialog, owner).dialog)
            return -__LINE__;
        // A visible dialog must not divert a confirmed chat submission.
        dialog[44] = 3;
        if (submitField(768, owner, false, dialog, owner).edit) return -__LINE__;
        void *separate = dialog;
        memcpy(dialog + 36, &separate, sizeof(separate));
        const auto chat = submitField(768, owner, false, dialog, owner);
        memcpy(dialog + 36, &box, sizeof(box));
        dialog[44] = 1;
        if (chat.owner != owner || chat.dialog || chat.edit != box ||
            submitField(512, owner, false, dialog, owner).edit)
            return -__LINE__;
        if (selectField(0, nullptr, owner).edit)
            return -__LINE__;
        phase = 1;
    }
    auto field = selectField(256, nullptr, owner);
    auto value = field.value();
    if (value != "Где можно арендовать машину?")
        return -__LINE__;
    if (phase == 1) {
        request(field, *f, "другая строка", true);
        draft.translated = "unfinished";
        submit(field, *f, draft.source);
        if (calls || draft.state != DraftState::Waiting)
            return -__LINE__;
        request(field, *f, value, false);
        if (draft.enterUntil || draft.queued)
            return -__LINE__;
        phase = 2;
    }
    request(field, *f, value, false);
    if (draft.state == DraftState::Waiting)
        return 0;
    if (draft.state != DraftState::Ready || draft.translated.find("car") == std::string::npos)
        return -__LINE__;
    testedTranslation = draft.translated;
    auto saved = process;
    process = reinterpret_cast<Process>(captureSubmit);
    submit(field, *f, value);
    if (calls != 1 || captured != testedTranslation)
        return -__LINE__;
    draft.field = field;
    draft.source = value;
    draft.mode = f->mode;
    draft.page = f->page;
    draft.translated = testedTranslation;
    beginEdit();
    text = L"Can I rent a car near the airport?";
    memcpy(edit + 0x4d, &text, 4);
    request(field, *f, field.value(), true);
    submit(field, *f, field.value());
    if (calls != 2 || captured != "Can I rent a car near the airport?" || submitting)
        return -__LINE__;
    draft.state = DraftState::Waiting;
    draft.enterUntil = GetTickCount64() + 1800;
    submitOriginal(field, *f, value);
    if (calls != 2 || draft.enterUntil || submitting)
        return -__LINE__;
    submitOriginal(field, *f, field.value());
    if (calls != 3 || captured != field.value() || draft.enterUntil || submitting)
        return -__LINE__;
    // A ready English-to-Russian draft must reach the native reader as CP1251.
    Frame russian = *f;
    russian.mode = 2;
    russian.page = 0;
    draft.field = field;
    draft.mode = russian.mode;
    draft.page = russian.page;
    draft.state = DraftState::Ready;
    draft.source = field.value();
    draft.translated = "Где аэропорт?";
    request(field, russian, field.value(), true);
    submit(field, russian, field.value());
    if (calls != 4 || captured != "\xC3\xE4\xE5 \xE0\xFD\xF0\xEE\xEF\xEE\xF0\xF2?")
        return -__LINE__;
    submitOriginal(field, russian, field.value());
    if (calls != 5 || captured != field.value() || submitting)
        return -__LINE__;
    // Exercise the alternate path when another UI owns input.submit.
    const bool previousMenu = settingsVisible.exchange(true);
    for (bool panel : {true, false}) {
        settingsVisible.store(panel);
        for (bool rightShift : {false, true}) {
            draft.field = field;
            draft.mode = russian.mode;
            draft.page = russian.page;
            draft.state = DraftState::Ready;
            draft.source = field.value();
            draft.translated = "Где аэропорт?";
            int before = calls;
            if (!routeKey(russian, field, WM_KEYDOWN, 0, rightShift) ||
                !routeKey(russian, field, WM_KEYDOWN, 1L << 30, !rightShift) ||
                !routeKey(russian, field, WM_CHAR, 0, false) ||
                !routeKey(russian, field, WM_KEYUP, 0, false) ||
                calls != before + 1 || enterHandled || submitting ||
                captured != (rightShift ? field.value() : std::string("\xC3\xE4\xE5 \xE0\xFD\xF0\xEE\xEF\xEE\xF0\xF2?")))
                return -__LINE__;
        }
    }
    // A competing UI may skip the byte reader entirely.
    const std::string english = field.value();
    static wchar_t direct[1025]{};
    fixtureSet = [](void *box, const std::string &line) {
        const wchar_t *ptr = direct;
        if (!MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, line.c_str(), -1, direct, 1025))
            return false;
        memcpy(static_cast<unsigned char *>(box) + 0x4d, &ptr, sizeof(ptr));
        return true;
    };
    // Dictionary clicks only seed an empty chat. No send and no dialog access.
    if (fillEmptyChat(field, "/pay ") != InsertResult::Occupied || field.value() != english ||
        !field.set("/login secret") || fillEmptyChat(field, "/pay ") != InsertResult::Occupied ||
        !field.set("") || fillEmptyChat(Field{owner, edit, true}, "/pay ") != InsertResult::Unavailable ||
        fillEmptyChat(field, "/pay ") != InsertResult::Inserted || field.value() != "/pay " ||
        calls != 9 || !field.set(english))
        return -__LINE__;
    process = reinterpret_cast<Process>(captureDirect);
    draft.field = field;
    draft.mode = russian.mode;
    draft.page = russian.page;
    draft.state = DraftState::Ready;
    draft.source = english;
    draft.translated = "Где аэропорт?";
    if (!routeKey(russian, field, WM_KEYDOWN, 0, false) ||
        !routeKey(russian, field, WM_KEYUP, 0, false) || captured != "Где аэропорт?" || calls != 10)
        return -__LINE__;
    if (!field.set(english) || field.value() != english)
        return -__LINE__;
    // A server command must reach the native dispatcher as one complete
    // line even when an ordinary chat RPC observer is active.
    const auto previousRpc = rpcOriginal;
    rpcOriginal = reinterpret_cast<Rpc>(captureReply);
    auto prepareCommand = [&] {
        clear();
        draft.field = field;
        draft.mode = russian.mode;
        draft.page = russian.page;
        draft.source = "/Xcmd   152 Hello";
        draft.body = draftBody(draft.source, false);
        draft.translated = "/Xcmd   152 Привет";
        draft.state = DraftState::Ready;
        return field.set(draft.source);
    };
    if (!prepareCommand()) return -__LINE__;
    draft.translated = "/other  152 Привет";
    submit(field, russian, field.value());
    if (calls != 10 || !prepareCommand()) return -__LINE__;
    draft.translated = "/Xcmd   " + std::string(121, 'a');
    submit(field, russian, field.value());
    if (calls != 10 || draft.error != -3 || field.value() != draft.source || !prepareCommand())
        return -__LINE__;
    if (!routeEnter(russian, field, false) || calls != 11 || captured != "/Xcmd   152 Привет")
        return -__LINE__;
    // A bypass and an arrow edit still need the server code page, even
    // when the system ANSI page is different. No network calls are made.
    Frame spanish = russian;
    spanish.page = 1;
    const auto previousProcess = process;
    process = reinterpret_cast<Process>(captureSubmit);
    const int beforeEncoding = calls;
    if (!field.set("/b ¿Cómo estás?") || !routeEnter(spanish, field, true) ||
        captured != "/b \xbf" "C\xf3mo est\xe1s?" || calls != beforeEncoding + 1)
        return -__LINE__;
    draft.field = field;
    draft.mode = spanish.mode;
    draft.page = spanish.page;
    draft.source = "/b Hello";
    draft.translated = "/b Hola";
    draft.body = 3;
    beginEdit();
    if (editingField(spanish, field, "") || editingField(spanish, field, "Hello") ||
        editingField(spanish, field, "/me Hola") || !editingField(spanish, field, "/b Mañana"))
        return -__LINE__;
    if (!field.set("/b Mañana") || !routeEnter(spanish, field, false) ||
        captured != "/b Ma\xf1" "ana" || calls != beforeEncoding + 2)
        return -__LINE__;
    for (auto sample : {"Привет", "/b Привет"}) {
        if (!field.set(sample) || !routeEnter(spanish, field, true) || draft.error != -4 ||
            calls != beforeEncoding + 2 || field.value() != sample ||
            !routeEnter(spanish, field, false) || draft.state != DraftState::Waiting ||
            calls != beforeEncoding + 2)
            return -__LINE__;
        clear();
    }
    if (!field.set("/me Привет")) return -__LINE__;
    draft.field = field;
    draft.page = spanish.page;
    draft.mode = spanish.mode;
    draft.source = "/b Hello";
    draft.body = 3;
    beginEdit();
    if (!routeEnter(spanish, field, false) || draft.state != DraftState::Waiting ||
        !draft.enterUntil || calls != beforeEncoding + 2)
        return -__LINE__;
    draft.editWhenReady = true;
    room::edit = "pending";
    UINT lost = WM_KILLFOCUS;
    LPARAM data = 0;
    consumeChatMessage(nullptr, lost, 0, data);
    if (draft.enterUntil || draft.editWhenReady || !room::edit.empty()) return -__LINE__;
    clear();
    draft.field = field;
    draft.source = "Old message";
    draft.translated = "Mensaje";
    draft.state = DraftState::Ready;
    submit(field, spanish, draft.source);
    if (calls != beforeEncoding + 2) return -__LINE__;
    clear();
    calls = beforeEncoding;
    process = previousProcess;
    rpcOriginal = previousRpc;
    if (!field.set(english)) return -__LINE__;
    fixtureSet = nullptr;
    settingsVisible.store(previousMenu);
    process = saved;
    auto savedClose = closeDialog;
    closeDialog = reinterpret_cast<Close>(captureDialog);
    auto reply = selectField(512, dialog, owner);
    Frame replyFrame;
    replyFrame.page = f->page;
    replyFrame.mode = f->mode;
    replyFrame.flags = 512;
    // A previous INPUT handle must not read or submit a reused password field.
    dialog[44] = 3;
    bool ok = reply.value().empty() && !reply.set("ignored");
    submitOriginal(reply, replyFrame, value);
    dialog[44] = 1;
    dialog[48] = 1;
    submitOriginal(reply, replyFrame, value);
    dialog[48] = 0;
    replyFrame.flags = 256;
    submitOriginal(reply, replyFrame, value);
    ok = ok && calls == 11;
    replyFrame.flags = 512;
    const bool savedViaKeys = dialogViaKeys;
    dialogViaKeys = false;
    ok = ok && !routeKey(replyFrame, reply, WM_KEYDOWN, 1, true) && originalRequested() &&
         filterReturn(WM_KEYDOWN, VK_RETURN, 1L << 30) &&
         !filterReturn(WM_KEYUP, VK_RETURN, 1L << 30) && !forwardedOriginal;
    dialogViaKeys = savedViaKeys;
    submitOriginal(reply, replyFrame, value);
    ok = ok && calls == 12 && buttonSeen == 1 && captured == value && !submitting;
    draft.field = reply;
    draft.source = value;
    draft.state = DraftState::Ready;
    draft.translated = testedTranslation;
    submit(reply, replyFrame, value);
    ok = ok && calls == 13 && buttonSeen == 1 && captured == testedTranslation && !submitting;
    // Historical German-language regression. No translation request or
    // simulated submit may consume the client's /phone command or INPUT.
    Frame german{};
    german.flags = 768;
    for (unsigned i = 1; i < sizeof(routes) / sizeof(routes[0]); ++i)
        if (routes[i].src == 0 && routes[i].dst == 7)
            german.mode = int(i);
    auto oldText = get<const wchar_t *>(edit, 0x4d);
    clear();
    ok = ok && german.mode && !nativeInput("12 people");
    for (const wchar_t *sample : {L"/phone", L" /phone 001", L"0012", L" 123 456 "}) {
        memcpy(edit + 0x4d, &sample, 4);
        auto original = reply.value();
        ok = ok && !original.empty() && !routeEnter(german, reply, false) &&
             !routeEnter(german, field, false) && draft.state == DraftState::Idle && !submitting &&
                 calls == 13 && reply.value() == original;
    }
    memcpy(edit + 0x4d, &oldText, 4);
    // The list remains owned by the client, including its selected row.
    int selected = 7;
    auto selection = &selected;
    memcpy(dialog + 32, &selection, sizeof selection);
    for (int style : {0, 1, 2, 3, 4, 5}) {
        dialog[44] = static_cast<unsigned char>(style);
        for (char button : {char(0), char(1)}) {
            if (style == 1 && button == 1)
                continue;
            const int before = calls;
            confirm(dialog, nullptr, button);
            ok = ok && calls == before + 1 && buttonSeen == button && !submitting &&
                 get<int *>(dialog, 32) == selection && selected == 7;
        }
    }
    memset(dialog + 32, 0, sizeof selection);
    closeDialog = savedClose;
    phase = 3;
    return ok ? checkRoom(*f) : -__LINE__;
}

// Poll a real outgoing model through the room editor and capture the full
// draft. The mock records host dispatches without a network connection.
// Exercise the real submission path with an already completed translation.
extern "C" bool st_check_command_echo(const char *source, const char *translated) {
    if (inputBase || room::editor || room::submit || room::assign || draft.state != DraftState::Idle)
        return false;
    Frame frame{};
    frame.flags = 257;
    frame.mode = 1;
    frame.page = 0;
    room::Text editor{};
    mockRoomAssign(&editor, nullptr, source, unsigned(strlen(source)));
    room::editor = &editor;
    room::updated = GetTickCount64();
    room::assign = reinterpret_cast<room::Assign>(mockRoomAssign);
    room::submit = mockRoomSend;
    Field field{&editor, &editor, false, 1};
    clear();
    draft.field = field;
    draft.mode = frame.mode;
    draft.page = frame.page;
    draft.source = field.value();
    draft.body = draftBody(draft.source, false);
    draft.translated = translated;
    draft.state = DraftState::Ready;
    const auto before = roomSends;
    if (draft.body != std::string::npos)
        submit(field, frame, field.value());
    bool sent = roomSends == before + 1 && roomSent == translated;
    clear();
    room::forget();
    room::submit = nullptr;
    room::assign = nullptr;
    return sent;
}

// Exercise the native command reader without sending to a game server.
extern "C" int st_check_spanish_draft(int mode, unsigned step, int page, int alternative) {
    static unsigned char edit[128]{};
    static void *owner[3]{nullptr, nullptr, edit};
    const wchar_t *source = L"/duda где находится автошкола?";
    memcpy(edit + 0x4d, &source, sizeof(source));
    Field field{owner, edit};
    Frame frame{};
    frame.flags = 256;
    frame.mode = mode;
    frame.page = page;
    frame.outgoingAlternative = alternative;
    const auto value = field.value();
    if (step == 0) {
        clear();
        request(field, frame, value, false);
        draft.started -= 65;
        request(field, frame, value, false);
        return draft.queued && !draft.finalRequested ? 1 : -__LINE__;
    }
    request(field, frame, value, false);
    if (draft.state == DraftState::Waiting) return 0;
    if (draft.state != DraftState::Ready) return -__LINE__;
    if (step == 1) {
        if (draft.translated != "/duda ¿Dónde está la autoescuela?" || !routeEnter(frame, field, false) ||
            !draft.finalRequested || !draft.enterUntil)
            return -__LINE__;
        draft.enterUntil = 1; // Simulate a response after the local grace period.
        return 1;
    }
    const auto previous = process;
    const int before = calls;
    process = reinterpret_cast<Process>(captureSubmit);
    bool sent = submitWhenReady(frame, field, value);
    process = previous;
    const bool ok = sent && calls == before + 1 && captured == "/duda \xbf" "D\xf3nde queda la autoescuela?" &&
                    !submitWhenReady(frame, field, value);
    clear();
    return ok ? 1 : -__LINE__;
}

extern "C" int st_check_command_draft(unsigned sample, int mode) {
    if (inputBase || sample > 1) return -__LINE__;
    static room::Text editor;
    Frame frame{};
    frame.flags = 256;
    frame.mode = mode;
    frame.page = 0;
    auto source = sample ? "/MiXeD   152 Where is the airport?" : "/do Andrew was ...";
    auto prefix = sample ? "/MiXeD   " : "/do ";
    roomValue = source;
    editor = room::Text::view(roomValue.c_str(), unsigned(roomValue.size()));
    room::editor = &editor;
    room::updated = GetTickCount64();
    room::assign = reinterpret_cast<room::Assign>(mockRoomAssign);
    room::submit = mockRoomSend;
    Field field{&editor, &editor, false, 1};
    request(field, frame, field.value(), false);
    if (draft.state == DraftState::Waiting) {
        return draft.translated.empty() || !draft.translated.compare(0, strlen(prefix), prefix) ? 0 : -__LINE__;
    }
    if (draft.state != DraftState::Ready || draft.translated == source ||
        draft.translated.compare(0, strlen(prefix), prefix) ||
        (sample && draft.translated.find("152") == std::string::npos))
        return -__LINE__;
    testedCommandSource = source;
    testedCommand = draft.translated;
    const auto before = roomSends;
    dispatchRoom(&frame, field, 1, false);
    if (roomSends != before + 1 || roomSent != testedCommand || roomRoute != 1) return -__LINE__;
    mockRoomAssign(&editor, nullptr, source, unsigned(strlen(source)));
    room::editor = &editor;
    room::updated = GetTickCount64();
    dispatchRoom(&frame, field, 0, true);
    if (roomSends != before + 2 || roomSent != source || roomRoute != 0) return -__LINE__;
    // Simulate the room accepting the full arrow edit, then a manual change.
    room::editor = &editor;
    room::updated = GetTickCount64();
    draft.field = field;
    draft.mode = mode;
    draft.state = DraftState::Ready;
    draft.source = room::expected = source;
    draft.body = strlen(prefix);
    draft.translated = room::edit = testedCommand;
    room::editAttempted = true;
    room::editEpoch = draft.epoch;
    mockRoomAssign(&editor, nullptr, testedCommand.data(), unsigned(testedCommand.size()));
    room::finishEdit(&editor);
    if (draft.state != DraftState::UseField || field.value() != testedCommand) return -__LINE__;
    auto edited = testedCommand + " 42";
    mockRoomAssign(&editor, nullptr, edited.data(), unsigned(edited.size()));
    dispatchRoom(&frame, field, 1, false);
    if (roomSends != before + 3 || roomSent != edited || roomRoute != 1) return -__LINE__;
    room::submit = nullptr;
    room::assign = nullptr;
    return 1;
}
