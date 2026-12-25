#include "client.h"
#include "input.h"
#include <commctrl.h>
#pragma comment(lib, "comctl32.lib")
extern "C" bool outgoing(const char *, unsigned);
extern "C" int outgoing_result(char *, unsigned);
extern "C" int encode_draft(unsigned, const char *, unsigned, char *, char *, bool, char * = nullptr);
namespace {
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
struct Field {
    void *owner = nullptr;
    void *edit = nullptr;
    bool dialog = false;
    unsigned id = 0;
    bool operator==(const Field &o) const {
        return owner == o.owner && edit == o.edit && dialog == o.dialog && id == o.id;
    }
    std::string value() const {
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

    if ((flags & 256) && get<int>(input, 0x14e0))
        return {input, get<void *>(input, 8)};
    return {};
}
Field active(unsigned flags) {
    return selectField(flags, get<void *>(inputBase, api.dialog), get<void *>(inputBase, api.input));
}
struct Draft {
    Field field;
    std::string source, translated;
    int mode = 0, page = 0, state = 0;
    ULONGLONG started = 0, enterUntil = 0;
    bool queued = false, receiving = false;
    std::string errorValue;
    int error = 0;
};
Draft draft;
void clear() {
    draft = {};
    hint = {};
}
bool command(const std::string &s) {
    auto first = s.find_first_not_of(" \t\r\n");
    return first == std::string::npos || s[first] == '/';
}
// Only the original UI submit routine sees these bytes, once, on its own thread.
struct Submit {
    void *edit;
    char bytes[129];
    bool consumed;
};
thread_local Submit *submitting = nullptr;
const char *__fastcall getText(void *edit, void *) {
    if (submitting && submitting->edit == edit) {
        submitting->consumed = true;
        return submitting->bytes;
    }
    return readText(edit);
}
void request(const Field &field, const Frame &f, const std::string &value, bool enter) {
    auto now = GetTickCount64();
    if (!(draft.field == field) || draft.page != f.page || draft.mode != f.mode) {
        clear();
    }
    if (draft.state != 3 && (draft.source != value || draft.state == 0)) {
        std::string keep;
        if (!draft.source.empty() && (value.find(draft.source) == 0 || draft.source.find(value) == 0 ||
                                      (value.size() >= 4 && value.compare(0, 4, draft.source, 0, 4) == 0)))
            keep = draft.translated;
        clear();
        draft.translated = std::move(keep);
        draft.field = field;
        draft.source = value;
        draft.started = now;
        draft.state = 1;
        draft.page = f.page;
        draft.mode = f.mode;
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
    if (!draft.queued && (enter || now - draft.started >= (value.back() == ' ' ? 0 : 65))) {
        draft.queued = outgoing(value.data(), unsigned(value.size()));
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
            draft.state = r > 0 ? 2 : -1;
            draft.started = now;
        }
    }
}
void submit(const Field &field, const Frame &f, const std::string &value) {
    if (draft.state != 2 && draft.state != 3)
        return;
    auto text = draft.state == 3 ? value : draft.translated;
    Submit sub{field.edit};
    char rest[4096]{};
    char first[513]{};
    int n = encode_draft(f.page, text.data(), unsigned(text.size()), sub.bytes, rest, field.dialog, first);
    // Other UI handlers can read the Unicode field directly, without calling GetText.
    if (n > 0 && inputBase && !field.dialog && draft.state == 2 && !field.set(first))
        n = -1;
    if (n < 1) {
        draft.errorValue = value;
        draft.error = n;
        draft.enterUntil = 0;
        return;
    }
    std::string tail(rest);
    clear();
    submitting = &sub;
    if (field.dialog)
        closeDialog(field.owner, 1);
    else
        process(field.owner);
    submitting = nullptr;
    if (!field.dialog && sub.consumed && !tail.empty() && get<void *>(inputBase, api.input) == field.owner) {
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
void onEnter(void *owner, bool dialog, bool original = false) {
    auto f = current();
    if (!f) {
        clear();
        if (dialog)
            closeDialog(owner, 1);
        else
            process(owner);
        return;
    }
    auto field = active(f->flags);
    if (!f->mode || (f->flags & 16) || !field.edit || field.owner != owner || field.dialog != dialog) {
        clear();
        if (dialog)
            closeDialog(owner, 1);
        else
            process(owner);
        return;
    }
    auto value = field.value();
    if (command(value)) {
        clear();
        if (dialog)
            closeDialog(owner, 1);
        else
            process(owner);
        return;
    }
    if (original && !dialog) {
        submitOriginal(field, *f, value);
        return;
    }
    request(field, *f, value, true);
    submit(field, *f, value);
}
void __fastcall sendChat(void *owner, void *) { onEnter(owner, false, (GetKeyState(VK_MENU) & 0x8000) != 0); }
void __fastcall confirm(void *owner, void *, char button) {
    if (button != 1 || get<int>(owner, 44) != 1) {
        clear();
        closeDialog(owner, button);
        return;
    }
    onEnter(owner, true);
}
int __fastcall cursor(void *owner, void *) {
    auto result = enableCursor(owner);
    afterChat();
    return result;
}
} // namespace
namespace {
HWND attached = nullptr;
// Read wheel input on the game's own UI thread while settings are open.
// Some clients consume queued messages before dispatch to the window.
HHOOK wheelQueue = nullptr;
LRESULT CALLBACK menuMessages(int code, WPARAM action, LPARAM data) {
    if (code == HC_ACTION && action == PM_REMOVE && settingsVisible.load()) {
        auto msg = reinterpret_cast<MSG *>(data);
        if (msg->message == WM_MOUSEWHEEL && msg->hwnd == attached) {
            scrollDelta.fetch_add(GET_WHEEL_DELTA_WPARAM(msg->wParam));
            msg->message = WM_NULL;
        }
    }
    return CallNextHookEx(nullptr, code, action, data);
}
void listenWheel(bool visible) {
    if (visible && !wheelQueue && attached)
        wheelQueue = SetWindowsHookExW(WH_GETMESSAGE, menuMessages, nullptr, GetCurrentThreadId());
    if (!visible && wheelQueue) {
        UnhookWindowsHookEx(wheelQueue);
        wheelQueue = nullptr;
    }
}
bool altHandled = false;
bool arrowDown = false;
ULONGLONG arrowDraft = 0;
unsigned editClicks = 0;
LRESULT CALLBACK chatKeys(HWND hwnd, UINT msg, WPARAM key, LPARAM data, UINT_PTR id, DWORD_PTR) {
    if (msg == WM_NCDESTROY) {
        listenWheel(false);
        RemoveWindowSubclass(hwnd, chatKeys, id);
        attached = nullptr;
        altHandled = false;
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
            return 0;
        }
        if (msg == WM_LBUTTONUP && arrowDown) {
            arrowDown = false;
            if (GetCapture() == hwnd)
                ReleaseCapture();
            if (inside && hint.since == arrowDraft) {
                ++editClicks;
                editDraft();
            }
            return 0;
        }
    }
    if (msg == WM_SETFOCUS || msg==WM_DISPLAYCHANGE || (msg==WM_SIZE && key!=SIZE_MINIMIZED) ||
        (msg==WM_SYSKEYUP && key==VK_RETURN && !altHandled) || (msg == WM_ACTIVATEAPP && key))
        restoreMenuCursor();
    if (msg == WM_KILLFOCUS) {
        altHandled = false;
        draft.enterUntil = 0;
    }
    if (msg == WM_MOUSEWHEEL && settingsVisible.load()) {
        scrollDelta.fetch_add(GET_WHEEL_DELTA_WPARAM(key));
        return 0;
    }
    if (key == VK_RETURN) {
        if (altHandled) {
            if (msg == WM_KEYUP || msg == WM_SYSKEYUP) {
                altHandled = false;
                return 0;
            }
            if (msg == WM_SYSCHAR || msg == WM_CHAR || msg == WM_SYSKEYDOWN || msg == WM_KEYDOWN)
                return 0;
        }
        if ((msg == WM_SYSKEYDOWN || msg == WM_KEYDOWN) && !settingsVisible.load()) {
            bool alt = (data & (1L << 29)) || (GetKeyState(VK_MENU) & 0x8000);
            auto f = current();
            if (f && f->mode && !(f->flags & 16)) {
                auto field = active(f->flags);
                bool take = !field.dialog || (dialogViaKeys && !alt);
                if (field.edit && take) {
                    altHandled = true;
                    if (!(data & (1L << 30)))
                        onEnter(field.owner, field.dialog, alt);
                    return 0;
                }
            }
        }
    }
    return DefSubclassProc(hwnd, msg, key, data);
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
void updateWheel(bool visible) { listenWheel(visible); }
void bindChatKeys(HWND hwnd) {
    if (!attached && hwnd && GetWindowThreadProcessId(hwnd, nullptr) == GetCurrentThreadId() &&
        SetWindowSubclass(hwnd, chatKeys, 1, 0))
        attached = hwnd;
}
void updateDraft(const Frame &f, bool focused) {
    auto field = active(f.flags);
    if (!focused || !field.edit || !f.mode || (f.flags & 16)) {
        clear();
        return;
    }
    auto value = field.value();
    if (command(value) && !(draft.state == 3 && draft.field == field && value.empty())) {
        clear();
        return;
    }
    request(field, f, value, false);
    auto now = GetTickCount64();
    if (draft.enterUntil && draft.state == 2 && now <= draft.enterUntil) {
        submit(field, f, value);
        return;
    }
    if (value != draft.errorValue)
        draft.error = 0;
    auto panel = get<void *>(field.owner, field.dialog ? 28 : 4);
    int x = get<int>(panel, 0x116) + get<int>(field.edit, 8);
    int y = get<int>(panel, 0x11a) + get<int>(field.edit, 12) + get<int>(field.edit, 20) + 5;
    hint = {draft.state == 3 ? draft.source : draft.translated,
            draft.error ? draft.error : draft.state,
            x,
            y,
            get<int>(field.edit, 16),
            draft.started,
            field.dialog};
}
static void beginEdit() {
    draft.state = 3;
    draft.enterUntil = 0;
    draft.error = 0;
}
void editDraft() {
    auto f = current();
    if (!f || draft.page != f->page || draft.mode != f->mode || (f->flags & 16) || draft.state != 2 ||
        !(active(f->flags) == draft.field) || draft.field.value() != draft.source)
        return;
    // A click below DXUT can move focus away from the native editor.
    reinterpret_cast<void(__stdcall *)(void *)>(inputBase + api.focus)(draft.field.edit);
    if (draft.field.set(draft.translated)) {
        beginEdit();
    }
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
bool testDraft() {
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
    if (!phase) {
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
    process = saved;
    return calls == 3 && captured == value && !draft.enterUntil && !submitting ? 1 : -__LINE__;
}
