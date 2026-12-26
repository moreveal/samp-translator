#include "client.h"
#include "input.h"
#include <commctrl.h>
#pragma comment(lib, "comctl32.lib")
extern "C" void chat_event(unsigned);
extern "C" unsigned translation_epoch();
extern "C" void cancel_draft();
extern "C" bool online_outgoing(bool);
extern "C" bool outgoing_preview(const char *, unsigned, bool);
extern "C" bool outgoing_route(const char *, unsigned, bool);
extern "C" int outgoing_result(char *, unsigned);
extern "C" int encode_draft(unsigned, const char *, unsigned, char *, char *, bool, char * = nullptr);
#include "room.inl"
#include "world_text.inl"
namespace {
#include "routes.h"
using Process = void(__thiscall *)(void *);
using Read = const char *(__thiscall *)(void *);
using Close = void(__thiscall *)(void *, char);
using Cursor = int(__thiscall *)(void *);
Process process;
bool dialogViaKeys = false;
Read readText;
Close closeDialog;
Cursor enableCursor;
template <class T> T get(void *p, int n) {
    T v{};
    if (p)
        memcpy(&v, static_cast<unsigned char *>(p) + n, sizeof(v));
    return v;
}
// The standalone editor stores its own writable UTF-16 buffer. A live
// client always uses the native setter and caret routines.
bool (*fixtureSet)(void *, const std::string &) = nullptr;
struct Field {
    void *owner = nullptr;
    void *edit = nullptr;
    bool dialog = false;
    unsigned id = 0;
    bool operator==(const Field &o) const {
        return owner == o.owner && edit == o.edit && dialog == o.dialog && id == o.id;
    }
    bool hosted() const { return edit && !dialog && id == 1; }
    // DXUT can reuse the same control for another dialog while a draft is
    // pending. Check style and identity before touching the editor again.
    bool currentInput() const {
        return !dialog || (owner && get<int>(owner, 40) && get<int>(owner, 44) == 1 &&
                           get<unsigned>(owner, 48) == id && get<void *>(owner, 36) == edit);
    }
    std::string value() const {
        if (!currentInput())
            return {};
        if (hosted()) {
            auto text = room::editor;
            if (!room::ready() || text != edit || !text->valid())
                return {};
            return {text->data(), text->length};
        }
        const auto s = get<const wchar_t *>(edit, 0x4d);
        if (!s)
            return {};
        int n = int(wcsnlen_s(s, 1025));
        if (n <= 0 || n > 1024)
            return {};
        char buf[4096];
        int count =
            WideCharToMultiByte(CP_UTF8, WC_ERR_INVALID_CHARS, s, n, buf, sizeof buf, nullptr, nullptr);
        return {buf, size_t(count)};
    }
    bool set(const std::string &str) const {
        if (!currentInput())
            return false;
        if (!inputBase)
            return fixtureSet && fixtureSet(edit, str);
        wchar_t text[1025]{};
        int count = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, str.c_str(), -1, text, 1025);
        if (count < 2)
            return false;
        // R3 CDXUTUnicodeBuffer::SetText and CDXUTEditBox::PlaceCaret.
        auto setWide = reinterpret_cast<bool(__thiscall *)(void *, const wchar_t *)>(inputBase + api.setWide);
        auto caret = reinterpret_cast<void(__thiscall *)(void *, int)>(inputBase + api.caret);
        auto e = static_cast<unsigned char *>(edit);
        if (!setWide(e + 0x4d, text))
            return false;
        int zero = 0, pos = count - 1;
        memcpy(e + 0x122, &zero, 4);
        caret(e, pos);
        memcpy(e + 0x11e, &pos, 4);
        return true;
    }
};
Field selectField(unsigned flags, void *d, void *input) {
    if (get<int>(d, 40)) {
        // Only DIALOG_STYLE_INPUT with independent consent. Never touch passwords.
        if (!(flags & 512) || get<int>(d, 44) != 1)
            return {};
        return {d, get<void *>(d, 36), true, get<unsigned>(d, 48)};
    }

    if (room::widget && (flags & 256) && get<int>(input, 0x14e0))
        return room::ready() ? Field{input, room::editor, false, 1} : Field{};
    if ((flags & 256) && get<int>(input, 0x14e0))
        return {input, get<void *>(input, 8)};
    return {};
}
Field active(unsigned flags) {
    return selectField(flags, get<void *>(inputBase, api.dialog), get<void *>(inputBase, api.input));
}
struct Draft {
    unsigned epoch = translation_epoch();
    Field field;
    std::string source, translated;
    int mode = 0, page = 0, state = 0;
    ULONGLONG started = 0, enterUntil = 0;
    bool queued = false, receiving = false, finalRequested = false, editWhenReady = false;
    std::string errorValue;
    int error = 0;
};
Draft draft;
void clear() {
    room::cancelEdit();
    if (draft.queued)
        cancel_draft();
    draft = {};
    hint = {};
}
bool command(const std::string &s) {
    auto first = s.find_first_not_of(" \t\r\n");
    return first == std::string::npos || s[first] == '/';
}
bool nativeInput(const std::string &value) {
    // Let the client submit a numeric field immediately, preserving leading
    // zeros and padding even when the reverse model is unavailable.
    return command(value) || value.find_first_not_of(" 0123456789") == std::string::npos;
}
// Only the original UI submit routine sees these bytes, once, on its own thread.
struct Submit {
    void *edit;
    char bytes[129]{};
    bool packet = false, consumed = false, dialog = false;
    unsigned id = 0, epoch = 0;
    std::string source;
};
thread_local Submit *submitting = nullptr;
const char *__fastcall getText(void *edit, void *) {
    if (submitting && !submitting->packet && submitting->edit == edit) {
        if (inputBase)
            chat_event(512);
        return submitting->bytes;
    }
    return readText(edit);
}
#include "outgoing_rpc.inl"
void request(const Field &field, const Frame &f, const std::string &value, bool enter, bool edit = false) {
    cancelPendingReply();
    auto now = GetTickCount64();
    if (draft.epoch != translation_epoch() || !(draft.field == field) || draft.page != f.page || draft.mode != f.mode) {
        clear();
    }
    if (draft.state != 3 && (draft.source != value || draft.state == 0)) {
        std::string keep;
        if (!draft.source.empty() && (value.find(draft.source) == 0 || draft.source.find(value) == 0 ||
                                      (value.size() >= 4 && value.compare(0, 4, draft.source, 0, 4) == 0)))
            keep = draft.translated;
        clear();
        draft.translated = std::move(keep);
        draft.epoch = translation_epoch();
        draft.field = field;
        draft.source = value;
        draft.started = now;
        draft.state = 1;
        draft.page = f.page;
        draft.mode = f.mode;
    }
    if (enter)
        draft.editWhenReady = false;
    if ((enter || edit) && draft.state != 3 && !draft.finalRequested && online_outgoing(field.dialog)) {
        if (draft.queued)
            cancel_draft();
        draft.finalRequested = true;
        draft.editWhenReady = edit;
        draft.queued = draft.receiving = false;
        draft.state = 1;
        draft.started = now;
    }
    if (enter && draft.state < 0) {
        draft.state = 1;
        draft.queued = false;
        draft.started = now;
    }
    if (enter && draft.state == 1)
        draft.enterUntil = now + 1800;
    if (draft.state != 1)
        return;
    if (now - draft.started > 180000 || value.size() > 1024) {
        draft.state = -1;
        draft.enterUntil = 0;
        return;
    }
    if (!draft.queued && (draft.finalRequested || enter || now - draft.started >= (value.back() == ' ' ? 0 : 65))) {
        auto enqueue = draft.finalRequested ? outgoing_route : outgoing_preview;
        draft.queued = enqueue(value.data(), unsigned(value.size()), field.dialog);
    }
    if (draft.queued) {
        char text[4096]{};
        int r = outgoing_result(text, sizeof text);
        if (r == 2) {
            // A partial hypothesis is display-only, never eligible for Enter.
            if (draft.receiving || strlen(text) >= draft.translated.size()) {
                draft.receiving = true;
                draft.translated = text;
            }
        } else if (r) {
            draft.translated = text;
            // Without an installed preview model, keep both explicit actions available.
            draft.state = r > 0 || (!draft.finalRequested && online_outgoing(field.dialog)) ? 2 : -1;
            draft.started = now;
        }
    }
}
void submit(const Field &field, const Frame &f, const std::string &value) {
    if (draft.state == 2 && !draft.finalRequested && online_outgoing(field.dialog))
        return;
    if (draft.epoch != translation_epoch() || (draft.state != 2 && draft.state != 3))
        return;
    if (field.dialog && (!(f.flags & 512) || (f.flags & 16) || !f.mode ||
                         !field.currentInput() || !(draft.field == field) ||
                         (draft.state == 2 && draft.source != value))) {
        clear();
        return;
    }
    cancelPendingReply();
    auto text = draft.state == 3 ? value : draft.translated;
    Submit sub{field.edit};
    char rest[4096]{};
    char first[513]{};
    int n = encode_draft(f.page, text.data(), unsigned(text.size()), sub.bytes, rest, field.dialog, first);
    if (field.hosted()) {
        if (!room::ready() || field.value() != value || !room::submit ||
            !room::assign || draft.epoch != translation_epoch())
            return;
        // The room owns its encoding and route. Never issue a second send
        // or silently truncate text that exceeds the client's field limit.
        if (n <= 0 || rest[0] || command(text)) {
            draft.error = n < 0 ? n : -1;
            draft.errorValue = value;
            draft.enterUntil = 0;
            return;
        }
        auto editor = room::editor;
        if (draft.state == 2) {
            room::assign(editor, text.data(), unsigned(text.size()));
            if (field.value() != text) {
                room::assign(editor, value.data(), unsigned(value.size()));
                draft.enterUntil = 0;
                return;
            }
        }
        clear();
        room::forget();
        room::submit(room::route);
        chat_event(1u << 30);
        return;
    }
    if (rpcOriginal && n > 0) {
        sub.packet = true;
        sub.dialog = field.dialog;
        sub.id = field.id;
        sub.epoch = draft.epoch;
        sub.source = nativeBytes(value);
        if (sub.source.empty() || sub.source.size() > 128 || command(text))
            n = -1;
    }
    // Other UI handlers can read the Unicode field directly, without calling GetText.
    if (!sub.packet && n > 0 && (inputBase || fixtureSet) && !field.dialog && draft.state == 2) {
        if (!field.set(first) || field.value() != first) {
            if (field.value() != value)
                field.set(value);
            n = -1;
        }
    }
    if (n < 1) {
        draft.errorValue = value;
        draft.error = n;
        draft.enterUntil = 0;
        return;
    }
    if (inputBase)
        chat_event(draft.state == 2 ? 128 : 256);
    std::string tail(rest);
    clear();
    auto previous = submitting;
    submitting = &sub;
    if (field.dialog)
        closeDialog(field.owner, 1);
    else
        process(field.owner);
    submitting = previous;
    if (sub.packet && sub.consumed)
        chat_event(512);
    if (sub.packet && !sub.consumed)
        return;
    // A direct Unicode reader can close the editor without calling GetText.
    // Reopen only the same input object, never overwrite a newly active field.
    if (!field.dialog && !tail.empty() && inputBase && get<void *>(inputBase, api.input) == field.owner &&
        !get<int>(field.owner, 0x14e0)) {
        reinterpret_cast<Process>(inputBase + api.open)(field.owner);
        auto next = active(f.flags);
        if (next == field && next.set(tail)) {
            draft.field = next;
            draft.mode = f.mode;
            draft.page = f.page;
            draft.state = 3;
            draft.started = GetTickCount64();
        }
    }
}
void submitOriginal(const Field &field, const Frame &f, const std::string &value) {
    clear();
    draft.field = field;
    draft.page = f.page;
    draft.mode = f.mode;
    draft.source = value;
    draft.state = 3;
    submit(field, f, value);
}
bool routeEnter(const Frame &f, const Field &field, bool original, bool repeat = false) {
    if (!f.mode || (f.flags & 16) || !field.edit)
        return false;
    const auto value = field.value();
    if (nativeInput(value))
        return false;
    if (!repeat) {
        if (original)
            submitOriginal(field, f, value);
        else {
            request(field, f, value, true);
            submit(field, f, value);
        }
    }
    return true;
}
void dispatchRoom(const Frame *frame, const Field &field, unsigned char route, bool original) {
    if (frame && frame->mode && (frame->flags & 272) == 256 && room::ready() &&
        field.hosted() && !original && !(draft.state == 3 && draft.field == field &&
        draft.epoch == translation_epoch() && draft.mode == frame->mode && draft.page == frame->page)) {
        room::route = route;
        if (routeEnter(*frame, field, false))
            return;
    }
    // Preserve the host route for commands, Alt+Enter and accepted edits.
    clear();
    room::forget();
    room::submit(route);
}
void __cdecl submitRoom(unsigned char route) {
    auto f = current();
    dispatchRoom(f.get(), f && room::ready() ? active(f->flags) : Field{}, route,
                 (GetKeyState(VK_MENU) & 0x8000) != 0);
}
void onEnter(void *owner, bool dialog, bool original = false) {
    auto f = current();
    if (f) {
        const auto field = active(f->flags);
        if (field.owner == owner && field.dialog == dialog && routeEnter(*f, field, original))
            return;
    }
    clear();
    if (dialog)
        closeDialog(owner, 1);
    else
        process(owner);
}
void __fastcall sendChat(void *owner, void *) { onEnter(owner, false, (GetKeyState(VK_MENU) & 0x8000) != 0); }
void __fastcall confirm(void *owner, void *, char button) {
    if (button != 1 || get<int>(owner, 44) != 1) {
        clear();
        closeDialog(owner, button);
        return;
    }
    onEnter(owner, true, (GetKeyState(VK_MENU) & 0x8000) != 0);
}
int __fastcall cursor(void *owner, void *) {
    auto result = enableCursor(owner);
    afterChat();
    return result;
}
} // namespace
namespace {
HWND attached = nullptr;
bool enterHandled = false;
bool routeKey(const Frame &f, const Field &field, UINT msg, LPARAM data, bool alt) {
    if (enterHandled) {
        if (msg == WM_KEYUP || msg == WM_SYSKEYUP)
            enterHandled = false;
        return true;
    }
    if (msg != WM_SYSKEYDOWN && msg != WM_KEYDOWN)
        return false;
    // The settings panel has no text editor. It must not pass a chat Enter
    // through to a competing submit owner while a translated draft is visible.
    if (field.dialog && !dialogViaKeys)
        return false;
    enterHandled = true;
    if (routeEnter(f, field, alt, (data & (1L << 30)) != 0))
        return true;
    enterHandled = false;
    return false;
}
bool handleEnter(UINT msg, WPARAM key, LPARAM data) {
    if (msg < WM_KEYFIRST || msg > WM_KEYLAST || key != VK_RETURN || submitting)
        return false;
    if (enterHandled) {
        if (msg == WM_KEYUP || msg == WM_SYSKEYUP)
            enterHandled = false;
        return true;
    }
    if (msg != WM_SYSKEYDOWN && msg != WM_KEYDOWN)
        return false;
    auto f = current();
    if (!f || !f->mode || (f->flags & 16))
        return false;
    const bool alt = (data & (1L << 29)) || (GetKeyState(VK_MENU) & 0x8000);
    const auto field = active(f->flags);
    if (field.hosted())
        return false; // The room must select the destination before translation.
    return routeKey(*f, field, msg, data, alt);
}
// Observe the game UI thread before an input owner handles the queued
// keystroke. A consumed Enter must not be dispatched a second time.
HHOOK wheelQueue = nullptr;
HHOOK enterQueue = nullptr;
// Only the game's own foreground editor and Return key are eligible.
// WH_KEYBOARD sees the normal UI thread event before WH_GETMESSAGE.
LRESULT CALLBACK editorReturn(int code, WPARAM key, LPARAM data) {
    if (code == HC_ACTION && key == VK_RETURN && attached && GetForegroundWindow() == attached) {
        const HWND focus = GetFocus();
        const bool released = (static_cast<ULONG_PTR>(data) & 0x80000000u) != 0;
        if ((enterHandled || focus == attached || IsChild(attached, focus)) &&
            handleEnter(released ? WM_KEYUP : WM_KEYDOWN, key, data)) {
            chat_event(65536);
            return 1;
        }
    }
    return CallNextHookEx(nullptr, code, key, data);
}
void listenEnter(bool enabled) {
    if (enabled && !enterQueue && attached) {
        enterQueue = SetWindowsHookExW(WH_KEYBOARD, editorReturn, nullptr, GetCurrentThreadId());
        chat_event(enterQueue ? 131072 : 262144);
    }
    if (!enabled && enterQueue) {
        UnhookWindowsHookEx(enterQueue);
        enterQueue = nullptr;
        enterHandled = false;
    }
}
HHOOK mouseQueue = nullptr;
std::atomic<int> scrollDelta{0}, rawDelta{0};

// Some clients consume mouse messages before DispatchMessage. Restrict
// observation to this window's UI thread and the visible settings menu.
bool menuWindow(HWND window) {
    return attached && settingsVisible.load() &&
           (window == attached || IsChild(attached, window));
}
LRESULT CALLBACK menuMouse(int code, WPARAM action, LPARAM data) {
    if (code == HC_ACTION && action == WM_MOUSEWHEEL) {
        const auto *event = reinterpret_cast<const MOUSEHOOKSTRUCTEX *>(data);
        if (menuWindow(event->hwnd)) {
            scrollDelta.fetch_add(GET_WHEEL_DELTA_WPARAM(event->mouseData));
            return 1; // The same wheel must not reach the queue a second time.
        }
    }
    return CallNextHookEx(nullptr, code, action, data);
}
void observeRawWheel(const RAWMOUSE &mouse) {
    if (mouse.usButtonFlags & RI_MOUSE_WHEEL)
        rawDelta.fetch_add(static_cast<SHORT>(mouse.usButtonData));
}
void readWheel(LPARAM data) {
    RAWINPUT raw{};
    UINT size = sizeof(raw);
    if (GetRawInputData(reinterpret_cast<HRAWINPUT>(data), RID_INPUT, &raw, &size,
                        sizeof(RAWINPUTHEADER)) == sizeof(RAWINPUT) &&
        raw.header.dwType == RIM_TYPEMOUSE)
        observeRawWheel(raw.data.mouse);
}

// Consume the whole press, but close only on the matching release.
bool escapeHeld = false;
bool consumeEscape(UINT msg, WPARAM key, LPARAM data) {
    if (key != VK_ESCAPE)
        return false;
    switch (msg) {
    case WM_KEYDOWN:
    case WM_SYSKEYDOWN:
        if (escapeHeld)
            return true;
        if (!settingsVisible.load() || (data & (1L << 30)))
            return false;
        escapeHeld = true;
        return true;
    case WM_CHAR:
    case WM_SYSCHAR:
        return escapeHeld;
    case WM_KEYUP:
    case WM_SYSKEYUP:
        if (!escapeHeld)
            return false;
        escapeHeld = false;
        if (settingsVisible.load())
            settingsCloseRequested.store(true);
        return true;
    default:
        return false;
    }
}

LRESULT CALLBACK menuMessages(int code, WPARAM action, LPARAM data) {
    if (code == HC_ACTION && action == PM_REMOVE) {
        auto msg = reinterpret_cast<MSG *>(data);
        if (msg->wParam == VK_ESCAPE && attached &&
            (msg->hwnd == attached || IsChild(attached, msg->hwnd)) &&
            consumeEscape(msg->message, msg->wParam, msg->lParam)) {
            msg->message = WM_NULL;
        } else if (msg->hwnd == attached && msg->wParam == VK_RETURN && msg->message >= WM_KEYFIRST &&
            msg->message <= WM_KEYLAST && handleEnter(msg->message, msg->wParam, msg->lParam)) {
            if (inputBase)
                chat_event(1024);
            msg->message = WM_NULL;
        } else if (msg->message == WM_INPUT && settingsVisible.load() &&
                   GetForegroundWindow() == attached) {
            // Observe existing foreground input without registering a device,
            // consuming WM_INPUT or changing the game's raw input target.
            readWheel(msg->lParam);
        } else if (msg->message == WM_MOUSEWHEEL && menuWindow(msg->hwnd)) {
            scrollDelta.fetch_add(GET_WHEEL_DELTA_WPARAM(msg->wParam));
            msg->message = WM_NULL;
        }
    }
    return CallNextHookEx(nullptr, code, action, data);
}
void listenWheel(bool visible) {
    if (settingsVisible.load() && visible && attached && !mouseQueue)
        mouseQueue = SetWindowsHookExW(WH_MOUSE, menuMouse, nullptr, GetCurrentThreadId());
    if ((!visible || !settingsVisible.load()) && mouseQueue) {
        UnhookWindowsHookEx(mouseQueue);
        mouseQueue = nullptr;
        scrollDelta.store(0);
        rawDelta.store(0);
    }
    if (visible && !wheelQueue && attached)
        wheelQueue = SetWindowsHookExW(WH_GETMESSAGE, menuMessages, nullptr, GetCurrentThreadId());
    if (!visible && wheelQueue) {
        UnhookWindowsHookEx(wheelQueue);
        wheelQueue = nullptr;
    }
}

bool arrowDown = false;
ULONGLONG arrowDraft = 0;
unsigned editClicks = 0;
extern "C" bool onlineKeyboard(UINT, WPARAM);
bool consumeChatMessage(HWND hwnd, UINT msg, WPARAM key, LPARAM data) {
    if (msg == WM_KILLFOCUS || msg == WM_NCDESTROY)
        escapeHeld = false;
    if (consumeEscape(msg, key, data))
        return true;
    if (settingsVisible.load() && onlineKeyboard(msg, key))
        return true;
    if (msg == WM_NCDESTROY) {
        listenEnter(false);
        listenWheel(false);
        attached = nullptr;
        enterHandled = false;
        arrowDown = false;
    }
    if (msg == WM_KILLFOCUS || msg == WM_CANCELMODE || msg == WM_CAPTURECHANGED)
        arrowDown = false;
    // Consume both halves of a click before DXUT processes an outside click.
    if (msg == WM_LBUTTONDOWN || msg == WM_LBUTTONDBLCLK || msg == WM_LBUTTONUP) {
        POINT point{short(LOWORD(data)), short(HIWORD(data))};
        bool inside = !settingsVisible.load() && hint.state == 2 && PtInRect(&editButton, point);
        if (msg != WM_LBUTTONUP && inside) {
            arrowDraft = hint.since;
            arrowDown = true;
            SetCapture(hwnd);
            return true;
        }
        if (msg == WM_LBUTTONUP && arrowDown) {
            arrowDown = false;
            if (GetCapture() == hwnd)
                ReleaseCapture();
            if (inside && hint.since == arrowDraft) {
                ++editClicks;
                editDraft();
            }
            return true;
        }
    }
    if (msg == WM_SETFOCUS || msg == WM_DISPLAYCHANGE || (msg == WM_SIZE && key != SIZE_MINIMIZED) ||
        (msg == WM_SYSKEYUP && key == VK_RETURN && !enterHandled) || (msg == WM_ACTIVATEAPP && key))
        restoreMenuCursor();
    if (msg == WM_KILLFOCUS) {
        enterHandled = false;
        draft.enterUntil = 0;
    }
    if (msg == WM_INPUT && !wheelQueue && settingsVisible.load() && GetForegroundWindow() == hwnd)
        readWheel(data);
    if (msg == WM_MOUSEWHEEL && settingsVisible.load()) {
        scrollDelta.fetch_add(GET_WHEEL_DELTA_WPARAM(key));
        return true;
    }
    return handleEnter(msg, key, data);
}
LRESULT CALLBACK chatKeys(HWND hwnd, UINT msg, WPARAM key, LPARAM data, UINT_PTR id, DWORD_PTR) {
    if (msg == WM_NCDESTROY)
        RemoveWindowSubclass(hwnd, chatKeys, id);
    if (consumeChatMessage(hwnd, msg, key, data))
        return 0;
    return DefSubclassProc(hwnd, msg, key, data);
}
// SetWindowSubclass installs a Unicode procedure. An ANSI editor can then
// see IsWindowUnicode == TRUE while still receiving single-byte WM_CHAR.
// Preserve the original window contract and the previous procedure chain.
WNDPROC previousAnsi = nullptr;
LRESULT CALLBACK chatKeysAnsi(HWND hwnd, UINT msg, WPARAM key, LPARAM data) {
    const auto previous = previousAnsi;
    if (msg == WM_NCDESTROY &&
        GetWindowLongPtrA(hwnd, GWLP_WNDPROC) == reinterpret_cast<LONG_PTR>(chatKeysAnsi))
        SetWindowLongPtrA(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(previous));
    if (consumeChatMessage(hwnd, msg, key, data))
        return 0;
    return CallWindowProcA(previous, hwnd, msg, key, data);
}
} // namespace
bool testEditClick(HWND hwnd) {
    if (inputBase || attached != hwnd || IsRectEmpty(&editButton))
        return false;
    auto before = editClicks;
    auto pt = MAKELPARAM((editButton.left + editButton.right) / 2, (editButton.top + editButton.bottom) / 2);
    SendMessageW(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, pt);
    if (!arrowDown)
        return false;
    SendMessageW(hwnd, WM_LBUTTONUP, 0, pt);
    return editClicks == before + 1 && !arrowDown;
}
int takeListWheel() {
    // When both paths report the same frame, prefer the legacy delta.
    const int legacy = scrollDelta.exchange(0);
    const int raw = rawDelta.exchange(0);
    return legacy ? legacy : raw;
}
void testListWheel(HWND hwnd) {
    RAWMOUSE raw{};
    raw.usButtonFlags = RI_MOUSE_WHEEL;
    raw.usButtonData = static_cast<USHORT>(-WHEEL_DELTA);
    observeRawWheel(raw);
    MOUSEHOOKSTRUCTEX event{};
    event.hwnd = hwnd;
    event.mouseData = MAKEWPARAM(0, -WHEEL_DELTA);
    menuMouse(HC_ACTION, WM_MOUSEWHEEL, reinterpret_cast<LPARAM>(&event));
}
void updateWheel(bool visible) {
    auto f = current();
    const bool outgoingEnabled = inputBase && f && f->mode && !(f->flags & 16) && (f->flags & 768);
    listenEnter(outgoingEnabled && (enterHandled || active(f->flags).edit));
    listenWheel(visible || escapeHeld || outgoingEnabled);
}
void bindChatKeys(HWND hwnd) {
    if (!attached && hwnd) {
        if (GetWindowThreadProcessId(hwnd, nullptr) != GetCurrentThreadId()) {
            chat_event(524288);
            return;
        }
        // Message queue handling does not depend on window subclass support.
        attached = hwnd;
        if (IsWindowUnicode(hwnd)) {
            if (!SetWindowSubclass(hwnd, chatKeys, 1, 0))
                chat_event(1048576);
        } else {
            previousAnsi = reinterpret_cast<WNDPROC>(
                SetWindowLongPtrA(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(chatKeysAnsi)));
            if (!previousAnsi)
                chat_event(1048576);
        }
    }
}
// Exercise the real window chain in the isolated test process. The owner
// selects its decoder at message time, just like a hosted chat editor.
// Exercise the real queue and packet builder with a local receiver.
namespace {
struct ReplyFixture {
    unsigned owner[16]{};
    unsigned calls = 0;
    bool valid = false;
};
thread_local ReplyFixture receiver;
bool __fastcall captureReply(void *client, void *, int *id, RpcStream *stream,
                             int priority, int reliability, char channel, bool timestamp) {
    ++receiver.calls;
    const char expected[] = {7, 0, 1, -1, -1, 5, 'f', 'i', 'n', 'a', 'l'};
    receiver.valid = client == &receiver && *id == 62 && stream->bits == sizeof(expected) * 8 &&
                     !memcmp(stream->data, expected, sizeof expected) && priority == 1 &&
                     reliability == 9 && channel == 0 && !timestamp;
    return receiver.valid;
}
}
extern "C" bool st_check_online_draft(bool dialog, bool edit) {
    clear();
    Frame frame{};
    frame.mode = 1;
    Field field{};
    field.dialog = dialog;
    request(field, frame, "Ready ", false);
    const auto revision = draft_revision();
    bool ok = draft.queued && !draft.finalRequested;
    request(field, frame, "Ready ", !edit, edit);
    const auto finalRevision = draft_revision();
    ok = ok && draft.queued && draft.finalRequested && revision != finalRevision &&
         draft.editWhenReady == edit && bool(draft.enterUntil) != edit;
    request(field, frame, "Ready ", !edit);
    ok = ok && draft_revision() == finalRevision;
    request(field, frame, "Changed ", false);
    ok = ok && draft.queued && !draft.finalRequested && !draft.enterUntil && !draft.editWhenReady;
    clear();
    return ok;
}
extern "C" bool st_check_delayed_reply(unsigned step) {
    Frame frame;
    frame.mode = 1;
    frame.flags = 512;
    frame.page = 3;
    if (!step) {
        receiver = {};
        receiver.owner[10] = 1;
        receiver.owner[11] = 1;
        receiver.owner[12] = 7;
        pending = {&receiver, receiver.owner, translation_epoch(), frame.profile, frame.page,
                   frame.mode, 1, 9, 0, false, {7, 0, 1, -1, -1, 6}};
        memcpy(pending.source, "source", 6);
        pending.length = 6;
        queueReply(pending);
    }
    if (step == 1) {
        receiver.owner[10] = 0;
        receiver.owner[11] = 0;
        receiver.owner[12] = ~0u;
    }
    void *dialog = step >= 2 ? nullptr : receiver.owner;
    bool waiting = advanceReply(frame, true, dialog, true, reinterpret_cast<Rpc>(captureReply));
    if (step < 2)
        return waiting && receiver.calls == 0;
    return !waiting && !pending.client && receiver.calls == 1 && receiver.valid;
}
extern "C" bool st_check_rpc() {
    Submit sub{};
    sub.packet = true;
    sub.source = "hello";
    memcpy(sub.bytes, "hi", 3);
    RpcStream in, out;
    composeRpc(in, "", 1, "hello");
    if (replaceRpc(sub, 50, in, out) || !replaceRpc(sub, 101, in, out) ||
        out.bits != 24 || memcmp(out.data, "\x02hi", 3) ||
        replaceRpc(sub, 101, in, out) || memcmp(in.data + 1, "hello", 5))
        return false;
    sub.consumed = false;
    composeRpc(in, "", 1, "/help");
    if (replaceRpc(sub, 101, in, out))
        return false;
    sub.dialog = true;
    sub.id = 513;
    char header[] = {1, 2, 1, -1, -1, 5};
    composeRpc(in, header, 6, "hello");
    unsigned owner[16]{};
    owner[12] = sub.id;
    owner[11] = 3;
    if (replyPacket(owner, in))
        return false;
    owner[11] = 1;
    owner[10] = 1;
    if (!replyPacket(owner, in))
        return false;
    owner[10] = 0;
    if (!replyPacket(owner, in) || replyPacket(nullptr, in))
        return false;
    Frame frame;
    frame.flags = 512;
    frame.mode = 1;
    PendingReply reply{};
    reply.dialog = owner;
    reply.mode = 1;
    reply.epoch = translation_epoch();
    memcpy(reply.header, header, 6);
    if (!replyStillValid(reply, frame, owner) ||
        finishReply(reply, 2, "partial", out) != ReplyAction::Wait ||
        finishReply(reply, 1, "/help", out) != ReplyAction::Cancel ||
        finishReply(reply, 1, "final", out) != ReplyAction::Send ||
        out.bits != 88 || memcmp(out.data, header, 6) || memcmp(out.data + 6, "final", 5))
        return false;
    ++frame.profile;
    if (replyStillValid(reply, frame, owner))
        return false;
    --frame.profile;
    owner[10] = 1;
    if (replyStillValid(reply, frame, owner))
        return false;
    reply.closed = false;
    ++owner[12];
    if (replyPacket(owner, in) || replyStillValid(reply, frame, owner))
        return false;
    in.data[2] = 0;
    if (replaceRpc(sub, 62, in, out))
        return false;
    in.data[2] = 1;
    in.data[0] = 2;
    if (replaceRpc(sub, 62, in, out))
        return false;
    in.data[0] = 1;
    in.bits--;
    if (replaceRpc(sub, 62, in, out))
        return false;
    in.bits++;
    return replaceRpc(sub, 62, in, out) && out.bits == 64 &&
           !memcmp(out.data, header, 5) && !memcmp(out.data + 5, "\x02hi", 3);
}
extern "C" bool st_check_editor_encoding() {
    if (attached)
        return false;
    WNDCLASSA wc{};
    wc.hInstance = GetModuleHandleW(nullptr);
    wc.lpszClassName = "SAMPTranslatorEditorTest";
    wc.lpfnWndProc = [](HWND h, UINT m, WPARAM w, LPARAM l) -> LRESULT {
        if (w == VK_ESCAPE && m >= WM_KEYFIRST && m <= WM_KEYLAST)
            return 1;
        if (m != WM_CHAR)
            return DefWindowProcA(h, m, w, l);
        if (IsWindowUnicode(h))
            return w;
        char byte = static_cast<char>(w);
        wchar_t decoded = 0;
        return MultiByteToWideChar(1251, 0, &byte, 1, &decoded, 1) == 1 ? decoded : 0;
    };
    if (!RegisterClassA(&wc))
        return false;
    HWND ansi = CreateWindowA(wc.lpszClassName, "", WS_POPUP, 0, 0, 1, 1, nullptr, nullptr,
                              wc.hInstance, nullptr);
    bool ok = ansi && !IsWindowUnicode(ansi);
    if (ansi) {
        const auto original = GetWindowLongPtrA(ansi, GWLP_WNDPROC);
        bindChatKeys(ansi);
        bindChatKeys(ansi);
        ok = ok && !IsWindowUnicode(ansi) &&
             GetWindowLongPtrA(ansi, GWLP_WNDPROC) != original &&
             SendMessageA(ansi, WM_CHAR, 'Z', 0) == 'Z' &&
             SendMessageA(ansi, WM_CHAR, 0xe2, 0) == L'в' &&
             SendMessageA(ansi, WM_CHAR, 0xff, 0) == L'я';
        const bool previous = settingsVisible.exchange(true);
        listenWheel(true);
        MSG event{};
        ok = ok && wheelQueue && PostMessageA(ansi, WM_KEYDOWN, VK_ESCAPE, 1) &&
             PeekMessageA(&event, ansi, WM_KEYDOWN, WM_KEYDOWN, PM_REMOVE) &&
             event.message == WM_NULL && !settingsCloseRequested.load() &&
             !SendMessageA(ansi, WM_KEYDOWN, VK_ESCAPE, 1L << 30) &&
             !SendMessageA(ansi, WM_CHAR, VK_ESCAPE, 0) &&
             !settingsCloseRequested.load() &&
             !SendMessageA(ansi, WM_KEYUP, VK_ESCAPE, 0) &&
             settingsCloseRequested.exchange(false);
        settingsVisible.store(false);
        ok = ok && SendMessageA(ansi, WM_KEYDOWN, VK_ESCAPE, 0) == 1 &&
             SendMessageA(ansi, WM_KEYUP, VK_ESCAPE, 0) == 1;
        settingsVisible.store(previous);
        DestroyWindow(ansi);
    }
    UnregisterClassA(wc.lpszClassName, wc.hInstance);
    if (!ok || attached)
        return false;
    HWND wide = CreateWindowW(L"EDIT", L"", WS_POPUP, 0, 0, 16, 16, nullptr, nullptr,
                              wc.hInstance, nullptr);
    if (!wide)
        return false;
    bindChatKeys(wide);
    SendMessageW(wide, WM_CHAR, L'в', 0);
    SendMessageW(wide, WM_CHAR, L'я', 0);
    wchar_t result[4]{};
    ok = IsWindowUnicode(wide) && GetWindowTextW(wide, result, 4) == 2 && !wcscmp(result, L"вя");
    DestroyWindow(wide);
    return ok && !attached;
}
void updateDraft(const Frame &f, bool focused, bool settings) {
    if (rpcOriginal) {
        rpcThread = GetCurrentThreadId();
        if (pumpReply(f, focused && !settings))
            return;
    }
    // Keep the draft visible, but never complete a queued send behind settings.
    if (settings && !settingsVisible.load()) {
        draft.enterUntil = 0;
        draft.editWhenReady = false;
    }
    auto field = active(f.flags);
    if (focused && field.edit && !field.dialog)
        chat_event(1u << 23);
    if (!focused || !field.edit || !f.mode || (f.flags & 16)) {
        if (!focused || !field.edit)
            room::forget();
        clear();
        return;
    }
    auto value = field.value();
    if (nativeInput(value) && !(draft.state == 3 && draft.field == field && value.empty())) {
        clear();
        return;
    }
    request(field, f, value, false);
    auto now = GetTickCount64();
    if (draft.editWhenReady && draft.state == 2) {
        draft.editWhenReady = false;
        editDraft();
        return;
    }
    if (draft.enterUntil && draft.state == 2 && now <= draft.enterUntil) {
        submit(field, f, value);
        return;
    }
    if (value != draft.errorValue)
        draft.error = 0;
    auto panel = get<void *>(field.owner, field.dialog ? 28 : 4);
    // Room editors mirror their final screen rectangle to the client control.
    auto geometry = field.hosted() ? get<void *>(field.owner, 8) : field.edit;
    if (!geometry)
        return;
    int x = get<int>(panel, 0x116) + get<int>(geometry, 8);
    // A dialog has its action buttons immediately below the editor.
    // Keep the actual top edge until ImGui has measured the wrapped draft.
    int y = get<int>(panel, 0x11a) + get<int>(geometry, 12);
    if (!field.dialog)
        y += get<int>(geometry, 20) + 5;
    hint = {draft.state == 3 ? draft.source : draft.translated,
            draft.error ? draft.error : draft.state,
            x,
            y,
            get<int>(geometry, 16),
            draft.started,
            field.dialog,
            !field.hosted() || (room::event && room::set),
            !field.hosted() || (room::submit && room::assign)};
}
static void beginEdit() {
    draft.state = 3;
    draft.enterUntil = 0;
    draft.error = 0;
}
// Do not bypass translation until the room confirms the requested revision.
void room::acceptEdit(room::Text *value) {
    if (draft.state == 2 && draft.field.hosted() && draft.field.edit == value &&
        draft.epoch == editEpoch && draft.source == expected && draft.translated == edit) {
        beginEdit();
        chat_event(1u << 31);
    }
}
void editDraft() {
    auto f = current();
    if (!f || draft.epoch != translation_epoch() || draft.page != f->page || draft.mode != f->mode || (f->flags & 16) || draft.state != 2 ||
        !(active(f->flags) == draft.field) || draft.field.value() != draft.source)
        return;
    if (!draft.finalRequested && online_outgoing(draft.field.dialog)) {
        auto field = draft.field;
        auto source = draft.source;
        request(field, *f, source, false, true);
        return;
    }
    if (draft.field.hosted()) {
        if (room::set && room::event) {
            room::edit = draft.translated;
            room::expected = draft.source;
            room::editEpoch = draft.epoch;
            draft.enterUntil = 0;
        }
        return;
    }
    // A click below DXUT can move focus away from the native editor.
    reinterpret_cast<void(__stdcall *)(void *)>(inputBase + api.focus)(draft.field.edit);
    if (draft.field.set(draft.translated)) {
        beginEdit();
    }
}
extern "C" bool st_install_rpc(void *target, size_t slot, size_t offset) {
    netSlot = slot;
    rpcOffset = offset;
    return st_end_scene(target, reinterpret_cast<void *>(outgoingRpc), reinterpret_cast<void **>(&rpcOriginal));
}
extern "C" void st_input(Process p, Read r, Close c, Cursor e) {

    dialogViaKeys = !c;
    process = p ? p : reinterpret_cast<Process>(inputBase + api.submit);
    readText = r;
    closeDialog = c ? c : reinterpret_cast<Close>(inputBase + api.confirm);
    enableCursor = e;
}
void *inputCallback(unsigned i) {
    switch (i) {
    case 7:
        return reinterpret_cast<void *>(&sendChat);
    case 8:
        return reinterpret_cast<void *>(&getText);
    case 9:
        return reinterpret_cast<void *>(&confirm);
    default:
        return reinterpret_cast<void *>(&cursor);
    }
}
bool testDraftPosition();
bool testDraft() {
    if (!testDraftPosition())
        return false;
    char bytes[129]{}, tail[4096]{};
    std::string s = "공항은 어디입니까?";
    if (encode_draft(2, s.data(), unsigned(s.size()), bytes, tail, false) != 18 || *tail)
        return false;
    if (encode_draft(0, s.data(), unsigned(s.size()), bytes, tail, false) >= 0)
        return false;
    return command(" /pay 7 200") && !command("taxi") && encode_draft(3, "/pay", 4, bytes, tail, false) < 0;
}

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
    draft.state = 2;
    draft.epoch = translation_epoch();
    auto requestEdit = [&] {
        room::expected = source;
        room::edit = translation;
        room::editEpoch = draft.epoch;
    };
    requestEdit();
    room::finishEdit(&editor); // No widget event for this frame.
    if (draft.state != 2 || !room::edit.empty())
        return false;
    requestEdit();
    room::editAttempted = true;
    room::finishEdit(&editor); // Host refused to replace the buffer.
    if (draft.state != 2)
        return false;
    auto old = editor;
    editor = room::Text::view(translation.c_str(), unsigned(translation.size()));
    requestEdit();
    room::editAttempted = true;
    ++room::editEpoch;
    room::finishEdit(&editor); // Settings changed during the click.
    if (draft.state != 2)
        return false;
    requestEdit();
    room::editAttempted = true;
    room::finishEdit(&editor);
    bool ok = draft.state == 3 && field.value() == translation && room::edit.empty();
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
    draft.state = 1;
    submit(field, frame, source);
    if (roomSends)
        return -__LINE__;
    draft.state = 2;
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
        draft.state = 2;
        draft.source = value;
        draft.translated = testedTranslation;
    };
    prepare(source);
    dispatchRoom(&enabled, field, 0, true);
    if (roomSends != 2 || roomRoute != 0 || roomSent != source)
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
    bool pending = roomSends == 4 && draft.state == 1 && draft.enterUntil;
    clear();
    room::forget();
    room::submit = nullptr;
    room::assign = nullptr;
    return pending ? 1 : -__LINE__;
}
} // namespace
extern "C" int st_check_editor() {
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
        // A registered command handler carries no trusted argument schema.
        for (auto line : {"/me waves", " /do open", "/sms 152 hello", "/sms hello 152",
                          "\t/login secret", "/sms", "/do /me", "/me 152 waves"})
            if (!command(line))
                return -__LINE__;
        if (command("Use /sms here"))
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
        if (calls || draft.state != 1)
            return -__LINE__;
        request(field, *f, value, false);
        if (draft.enterUntil || draft.queued)
            return -__LINE__;
        phase = 2;
    }
    request(field, *f, value, false);
    if (draft.state == 1)
        return 0;
    if (draft.state != 2 || draft.translated.find("car") == std::string::npos)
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
    draft.state = 1;
    draft.enterUntil = GetTickCount64() + 1800;
    submitOriginal(field, *f, value);
    if (calls != 3 || captured != value || draft.enterUntil || submitting)
        return -__LINE__;
    // A ready English-to-Russian draft must reach the native reader as CP1251.
    Frame russian = *f;
    russian.mode = 2;
    russian.page = 0;
    draft.field = field;
    draft.mode = russian.mode;
    draft.page = russian.page;
    draft.state = 2;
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
        for (bool alt : {false, true}) {
            draft.field = field;
            draft.mode = russian.mode;
            draft.page = russian.page;
            draft.state = 2;
            draft.source = field.value();
            draft.translated = "Где аэропорт?";
            int before = calls;
            if (!routeKey(russian, field, WM_KEYDOWN, 0, alt) ||
                !routeKey(russian, field, WM_KEYDOWN, 1L << 30, alt) ||
                !routeKey(russian, field, WM_CHAR, 0, alt) ||
                !routeKey(russian, field, WM_KEYUP, 0, alt) ||
                calls != before + 1 || enterHandled || submitting ||
                captured != (alt ? field.value() : std::string("\xC3\xE4\xE5 \xE0\xFD\xF0\xEE\xEF\xEE\xF0\xF2?")))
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
    process = reinterpret_cast<Process>(captureDirect);
    draft.field = field;
    draft.mode = russian.mode;
    draft.page = russian.page;
    draft.state = 2;
    draft.source = english;
    draft.translated = "Где аэропорт?";
    if (!routeKey(russian, field, WM_KEYDOWN, 0, false) ||
        !routeKey(russian, field, WM_KEYUP, 0, false) || captured != "Где аэропорт?" || calls != 10)
        return -__LINE__;
    if (!field.set(english) || field.value() != english)
        return -__LINE__;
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
    ok = ok && calls == 10;
    replyFrame.flags = 512;
    submitOriginal(reply, replyFrame, value);
    ok = ok && calls == 11 && buttonSeen == 1 && captured == value && !submitting;
    draft.field = reply;
    draft.source = value;
    draft.state = 2;
    draft.translated = testedTranslation;
    submit(reply, replyFrame, value);
    ok = ok && calls == 12 && buttonSeen == 1 && captured == testedTranslation && !submitting;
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
             !routeEnter(german, field, false) && !draft.state && !submitting &&
             calls == 12 && reply.value() == original;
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

extern "C" unsigned room_start() {
    HMODULE modules[1024]{};
    DWORD bytes = 0;
    if (!EnumProcessModules(GetCurrentProcess(), modules, sizeof(modules), &bytes) || bytes > sizeof(modules))
        return 0;
    room::Layout found;
    HMODULE owner = nullptr;
    for (unsigned i = 0; i < bytes / sizeof(HMODULE); ++i) {
        HMODULE candidate{};
        if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                                reinterpret_cast<LPCWSTR>(modules[i]), &candidate))
            continue;
        room::Layout layout;
        if (!room::identify(candidate, layout) ||
            !roomCapabilities(layout.bits())) {
            FreeLibrary(candidate);
            continue;
        }
        if (owner) {
            FreeLibrary(candidate);
            FreeLibrary(owner);
            return 0;
        }
        owner = candidate;
        found = layout;
    }
    if (!owner)
        return 0;
    auto m = found.entry;
    auto mask = roomCapabilities(found.bits());
    unsigned active = 0;
    if (mask & 1) {
        room::drawEntry = m[0];
        room::measureEntry = m[1];
        room::measure = reinterpret_cast<room::Measure>(m[1]);
        if (room_attach(m[0], reinterpret_cast<void *>(room::present), reinterpret_cast<void **>(&room::draw)))
            active |= 1;
        if ((active & 1) && (found.bits() & 0x180) == 0x180) {
            room::inlineEntry = m[7];
            room::inlineMeasure = reinterpret_cast<room::InlineMeasure>(m[8]);
            if (room_attach(m[7], reinterpret_cast<void *>(room::presentInline),
                            reinterpret_cast<void **>(&room::inlineDraw)))
                active |= 16;
        }
    }
    if (mask & 2) {
        room::chatCallback = m[3];
        if (room_attach(m[2], reinterpret_cast<void *>(room::onWidget), reinterpret_cast<void **>(&room::widget))) {
            active |= 2;
            if (mask & 8) {
                room::assign = reinterpret_cast<room::Assign>(m[6]);
                if (room_attach(m[5], reinterpret_cast<void *>(submitRoom), reinterpret_cast<void **>(&room::submit)))
                    active |= 8;
            }
            if (mask & 4) {
                room::set = reinterpret_cast<room::Set>(m[4]);
                if (room_attach(m[3], reinterpret_cast<void *>(room::onEvent), reinterpret_cast<void **>(&room::event)))
                    active |= 4;
            }
        }
    }
    // Retain a reference while any callbacks can execute.
    if (!active && !room::widget)
        FreeLibrary(owner);
    return active;
}
