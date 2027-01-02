#include "../client.h"
#include "input.h"
#include "../system_font.h"
#include "atlas.h"
#include <commctrl.h>
#pragma comment(lib, "comctl32.lib")
extern "C" void chat_event(unsigned);
extern "C" unsigned translation_epoch();
extern "C" void cancel_draft();
extern "C" bool online_outgoing(bool);
extern "C" bool outgoing_preview(const char *, unsigned, bool);
extern "C" bool outgoing_command(const char *, unsigned, unsigned, unsigned);
extern "C" bool outgoing_route(const char *, unsigned, bool);
extern "C" int outgoing_result(char *, unsigned);
extern "C" int encode_draft(unsigned, const char *, unsigned, char *, char *, bool, char * = nullptr, int = -1);
extern "C" int encode_command_draft(unsigned, const char *, unsigned, unsigned, char *, int);
#include <intrin.h>
#include <cfloat>
#include "imgui.h"
#include "imgui_internal.h"
#include "room.inl"
#include "../display/room_flow.inl"
#include "../display/room_controls.inl"
#include "../display/room_fonts.inl"
#include "../display/imgui_hooks.inl"
#include "../fixture/imgui_history.inl"
#include "../fixture/room_fonts.inl"
#include "../fixture/room_controls.inl"
#include "../display/world_text.inl"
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
// Check common credential verbs before copying a chat line. Custom server
// commands have no general way to indicate that their arguments are secret.
template<class Char> bool credentialEntry(const Char *s, size_t limit) {
    size_t i = 0;
    while (i < limit && (s[i] == ' ' || s[i] == '\t')) ++i;
    if (i == limit || s[i] != '/') return false;
    char name[24]{};
    size_t n = 0;
    for (++i; i < limit && s[i] && s[i] != ' ' && s[i] != '\t'; ++i) {
        if (n + 1 == sizeof(name) || unsigned(s[i]) >= 128) return false;
        name[n++] = char(s[i] >= 'A' && s[i] <= 'Z' ? s[i] + 32 : s[i]);
    }
    for (auto privateVerb : {"login", "log", "register", "reg", "password", "pass", "changepass",
                             "changepassword", "setpassword", "auth", "pin", "2fa"})
        if (!strcmp(name, privateVerb)) return true;
    return false;
}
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
            if (!room::ready() || text != edit || !text->valid() ||
                credentialEntry(text->data(), text->length))
                return {};
            return {text->data(), text->length};
        }
        const auto s = get<const wchar_t *>(edit, 0x4d);
        if (!s || (!dialog && credentialEntry(s, 1024)))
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
        if (!api.setWide || !api.caret)
            return false;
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
// A native chat submit identifies its own owner even when a dialog also
// owns the keyboard. Never inspect a dialog field from the chat callback.
Field submitField(unsigned flags, void *owner, bool dialog, void *panel, void *input) {
    if (!dialog && owner && owner == input) {
        auto chat = selectField(flags, nullptr, input);
        if (get<int>(panel, 40) && chat.edit == get<void *>(panel, 36))
            return {};
        return chat;
    }
    return selectField(flags, panel, input);
}
Field active(unsigned flags) {
    return selectField(flags, get<void *>(inputBase, api.dialog), get<void *>(inputBase, api.input));
}
// These values are also used by the draft hint. The Rust reply uses a
// separate set of status codes.
enum class DraftState : int { Failed = -1, Idle, Waiting, Ready, UseField };
enum class DraftResult : int { Failed = -1, Pending, Final, Preview };

struct Draft {
    unsigned epoch = translation_epoch();
    Field field;
    std::string source, translated;
    size_t body = 0;
    int mode = 0, page = 0;
    DraftState state = DraftState::Idle;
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
// Chat has one structural boundary. Everything from the slash through the
// first word and its separators is owned by the editor. Do not interpret
// IDs, names or argument positions. Dialog replies keep their existing rules.
size_t draftBody(const std::string &value, bool dialog) {
    constexpr auto skip = std::string::npos;
    if (!command(value)) return value.find_first_not_of(" 0123456789") == skip ? skip : 0;
    if (dialog || value.find_first_of("\t\r\n") != skip ||
        credentialEntry(value.data(), value.size())) return skip;
    auto slash = value.find_first_not_of(' ');
    if (slash == skip) return skip;
    auto end = value.find(' ', slash);
    if (end == skip || end == slash + 1) return skip;
    auto body = value.find_first_not_of(' ', end);
    if (body == skip || value[body] == '/' ||
        value.find_first_not_of(" 0123456789", body) == skip) return skip;
    return body;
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
// The host can select a room or confirm a dialog after Shift is released.
// Retain the modifier only for that Return press.
bool forwardedOriginal = false;
bool rightShiftHeld() {
    return (GetKeyState(VK_RSHIFT) & 0x8000) != 0;
}
bool originalRequested() {
    return forwardedOriginal || (rightShiftHeld() && (GetKeyState(VK_RETURN) & 0x8000));
}
#include "outgoing_rpc.inl"
// Keep direct editing only inside the same command body.
bool editingField(const Frame &f, const Field &field, const std::string &value) {
    if (draft.state != DraftState::UseField || !(draft.field == field) ||
        draft.epoch != translation_epoch() || draft.mode != f.mode || draft.page != f.page)
        return false;
    const auto body = draftBody(value, field.dialog);
    return body != std::string::npos && body == draft.body &&
           value.compare(0, body, draft.source, 0, body) == 0;
}
void request(const Field &field, const Frame &f, const std::string &value, bool enter, bool edit = false) {
    cancelPendingReply();
    const auto body = draftBody(value, field.dialog);
    if (body == std::string::npos) {
        clear();
        return;
    }
    auto now = GetTickCount64();
    if (draft.epoch != translation_epoch() || !(draft.field == field) || draft.page != f.page || draft.mode != f.mode) {
        clear();
    }
    if (draft.state == DraftState::UseField && !editingField(f, field, value))
        clear();
    if (draft.state != DraftState::UseField && (draft.source != value || draft.state == DraftState::Idle)) {
        std::string keep;
        if (body == draft.body && !draft.source.empty() &&
            (value.find(draft.source) == 0 || draft.source.find(value) == 0 ||
             (!body && value.size() >= 4 && value.compare(0, 4, draft.source, 0, 4) == 0)))
            keep = draft.translated;
        clear();
        draft.translated = std::move(keep);
        draft.epoch = translation_epoch();
        draft.field = field;
        draft.source = value;
        draft.body = body;
        draft.started = now;
        draft.state = DraftState::Waiting;
        draft.page = f.page;
        draft.mode = f.mode;
    }
    if (enter)
        draft.editWhenReady = false;
    if ((enter || edit) && draft.state != DraftState::UseField && !draft.finalRequested && online_outgoing(field.dialog)) {
        if (draft.queued)
            cancel_draft();
        draft.finalRequested = true;
        draft.editWhenReady = edit;
        draft.queued = draft.receiving = false;
        draft.state = DraftState::Waiting;
        draft.started = now;
    }
    if (enter && draft.state == DraftState::Failed) {
        draft.error = 0;
        draft.state = DraftState::Waiting;
        draft.queued = false;
        draft.started = now;
    }
    if (enter && draft.state == DraftState::Waiting)
        draft.enterUntil = now + 1800;
    if (draft.state != DraftState::Waiting)
        return;
    if (now - draft.started > 180000 || value.size() > 4096) {
        draft.state = DraftState::Failed;
        draft.enterUntil = 0;
        return;
    }
    if (!draft.queued && (draft.finalRequested || enter || now - draft.started >= (value.back() == ' ' ? 0 : 65))) {
        auto enqueue = draft.finalRequested ? outgoing_route : outgoing_preview;
        draft.queued = draft.finalRequested && body && !field.hosted()
            ? outgoing_command(value.data(), unsigned(value.size()), unsigned(body), f.page)
            : enqueue(value.data() + body, unsigned(value.size() - body), field.dialog);
    }
    if (draft.queued) {
        char text[4096]{};
        const auto result = static_cast<DraftResult>(outgoing_result(text, sizeof text));
        if (result == DraftResult::Preview) {
            // A partial hypothesis is display-only, never eligible for Enter.
            if (draft.receiving || body + strlen(text) >= draft.translated.size()) {
                draft.receiving = true;
                draft.translated = value.substr(0, body) + text;
            }
        } else if (result != DraftResult::Pending) {
            draft.translated = *text ? value.substr(0, body) + text : std::string{};
            // Without an installed preview model, keep both explicit actions available.
            draft.state = result == DraftResult::Final || (!draft.finalRequested && online_outgoing(field.dialog))
                              ? DraftState::Ready : DraftState::Failed;
            draft.started = now;
        }
    }
}
void submit(const Field &field, const Frame &f, const std::string &value) {
    if (draft.state == DraftState::Ready && !draft.finalRequested && online_outgoing(field.dialog))
        return;
    if (draft.epoch != translation_epoch() || (draft.state != DraftState::Ready && draft.state != DraftState::UseField))
        return;
    if (field.dialog && (!(f.flags & 512) || (f.flags & 16) || !f.mode ||
                         !field.currentInput() || !(draft.field == field) ||
                         (draft.state == DraftState::Ready && draft.source != value))) {
        clear();
        return;
    }
    cancelPendingReply();
    if (!field.dialog && (!(draft.field == field) || field.value() != value ||
        (draft.state == DraftState::Ready && draft.source != value)))
        return;
    auto text = draft.state == DraftState::UseField ? value : draft.translated;
    Submit sub{field.edit};
    char rest[4096]{};
    char first[513]{};
    const bool translated = draft.state == DraftState::Ready;
    const auto prefix = translated ? draft.body : draftBody(value, field.dialog);
    const bool isCommand = prefix != 0 && prefix != std::string::npos;
    int n;
    if (isCommand) {
        if (field.dialog || !(draft.field == field) || (translated && draft.source != value) ||
            field.value() != value || prefix != draftBody(value, false) ||
            text.compare(0, prefix, value, 0, prefix) != 0) {
            clear();
            return;
        }
    }
    if (field.hosted()) {
        if (!room::ready() || field.value() != value || !room::submit ||
            !room::assign || draft.epoch != translation_epoch())
            return;
        // The room owns its encoding and route. Never issue a second send
        // or silently truncate text that exceeds the client's field limit.
        const auto body = isCommand ? prefix : 0;
        if (text.size() > 4096 || text.size() <= body || command(text.substr(body)) ||
            text.find_first_of("\t\r\n") != std::string::npos) {
            draft.error = -1;
            draft.errorValue = value;
            draft.enterUntil = 0;
            return;
        }
        auto editor = room::editor;
        if (draft.state == DraftState::Ready) {
            room::assign(editor, text.data(), unsigned(text.size()));
            if (field.value() != text) {
                room::assign(editor, value.data(), unsigned(value.size()));
                draft.error = -3;
                draft.errorValue = value;
                draft.enterUntil = 0;
                return;
            }
        }
        ChatSend receipt{draft.epoch};
        receipt.text = text.substr(body);
        if (draft.state == DraftState::Ready)
            receipt.original = value.substr(body);
        clear();
        room::forget();
        submitChat(std::move(receipt), true, [] { room::submit(room::route); });
        chat_event(1u << 30);
        return;
    }
    if (isCommand) {
        n = encode_command_draft(f.page, text.data(), unsigned(text.size()), unsigned(prefix), sub.bytes,
                                 translated ? f.outgoingAlternative : -1);
        if (n > 0 && text.size() < sizeof(first)) memcpy(first, text.c_str(), text.size() + 1);
        else if (n > 0) n = -3;
    } else {
        n = encode_draft(f.page, text.data(), unsigned(text.size()), sub.bytes, rest, field.dialog, first,
                         draft.state == DraftState::Ready ? f.outgoingAlternative : -1);
    }
    ChatSend receipt{draft.epoch};
    if (!field.dialog && n > 0) {
        // The dispatcher needs the full line. A server can echo only the
        // body, so reuse the exact prefix boundary checked above.
        const auto body = isCommand ? prefix : 0;
        receipt.text = first + body;
        if (!rest[0] && translated)
            receipt.original = value.substr(body);
        else if (isCommand && draft.translated == value && draft.body == prefix && draft.source.size() > prefix)
            receipt.original = draft.source.substr(prefix);
    }
    // Let the client's own command dispatcher choose local handling or a
    // server command. The chat RPC carries ordinary messages only.
    if (!isCommand && rpcOriginal && n > 0) {
        sub.packet = true;
        sub.dialog = field.dialog;
        sub.id = field.id;
        sub.epoch = draft.epoch;
        sub.source = nativeBytes(value);
        if (sub.source.empty() || sub.source.size() > 128 || command(text))
            n = -1;
    }
    // Other UI handlers can read the Unicode field directly, without calling GetText.
    if (!sub.packet && n > 0 && (inputBase || fixtureSet) && !field.dialog && draft.state == DraftState::Ready) {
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
        chat_event(draft.state == DraftState::Ready ? 128 : 256);
    std::string tail(rest);
    clear();
    auto previous = submitting;
    submitting = &sub;
    if (field.dialog)
        closeDialog(field.owner, 1);
    else
        submitChat(std::move(receipt), !sub.packet, [&] { process(field.owner); });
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
            draft.state = DraftState::UseField;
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
    draft.body = draftBody(value, field.dialog);
    draft.state = DraftState::UseField;
    submit(field, f, value);
    // A failed bypass belongs to this keypress only. A later plain Enter
    // must translate the current field, even when the editor was reused.
    if (draft.error && draft.state == DraftState::UseField)
        draft.state = DraftState::Failed;
}
bool routeEnter(const Frame &f, const Field &field, bool original, bool repeat = false) {
    if (!f.mode || (f.flags & 16) || !field.edit)
        return false;
    const auto value = field.value();
    if (draftBody(value, field.dialog) == std::string::npos) {
        clear();
        return false;
    }
    // Explicit bypass and edits skip the model, not server encoding.
    // Bare commands and credentials already returned above.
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
// An edited or bypassed command keeps the submitted body, never an older
// draft. Use the same eligibility and credential checks as the preview.
ChatSend fieldReceipt(const Frame &frame, const Field &field, const std::string &value) {
    ChatSend receipt{translation_epoch()};
    if (command(value) && !(frame.flags & 256))
        return receipt;
    const auto body = draftBody(value, false);
    if (body == std::string::npos)
        return receipt;
    receipt.text = value.substr(body);
    if (draft.state == DraftState::UseField && draft.field == field &&
        draft.epoch == receipt.epoch && draft.page == frame.page && draft.mode == frame.mode &&
        draft.translated == value && draft.body == body && draft.source.size() > body)
        receipt.original = draft.source.substr(body);
    return receipt;
}
void dispatchRoom(const Frame *frame, const Field &field, unsigned char route, bool original) {
    if (frame && frame->mode && (frame->flags & 272) == 256 && room::ready() &&
        field.hosted() && !original && !editingField(*frame, field, field.value())) {
        room::route = route;
        if (routeEnter(*frame, field, false))
            return;
    }
    // Preserve the host route for commands, RShift+Enter and accepted edits.
    ChatSend receipt{translation_epoch()};
    if (frame && field.hosted())
        receipt = fieldReceipt(*frame, field, field.value());
    clear();
    room::forget();
    submitChat(std::move(receipt), true, [&] { room::submit(route); });
}
void __cdecl submitRoom(unsigned char route) {
    auto f = current();
    dispatchRoom(f.get(), f && f->mode && !(f->flags & 16) && room::ready() ? active(f->flags | 256) : Field{}, route,
                 originalRequested());
}
void onEnter(void *owner, bool dialog, bool original = false) {
    auto f = current();
    ChatSend receipt{translation_epoch()};
    if (f) {
        const auto field = submitField(f->flags, owner, dialog, get<void *>(inputBase, api.dialog),
                                       get<void *>(inputBase, api.input));
        if (field.owner == owner && field.dialog == dialog && routeEnter(*f, field, original))
            return;
        if (!dialog && (!rpcOriginal || (f->flags & 256)) && f->mode && !(f->flags & 16)) {
            auto chat = active(f->flags | 256);
            if (chat.owner == owner && chat.edit && !chat.dialog) {
                auto value = chat.value();
                if (!rpcOriginal || command(value))
                    receipt = fieldReceipt(*f, chat, value);
            }
        }
    }
    clear();
    if (dialog)
        closeDialog(owner, 1);
    else
        submitChat(std::move(receipt), true, [&] { process(owner); });
}
void __fastcall sendChat(void *owner, void *) { onEnter(owner, false, originalRequested()); }
void __fastcall confirm(void *owner, void *, char button) {
    if (button != 1 || get<int>(owner, 44) != 1) {
        clear();
        closeDialog(owner, button);
        return;
    }
    onEnter(owner, true, originalRequested());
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
bool heldReturn(UINT msg, LPARAM data) {
    const bool consume = enterHandled || (msg == WM_KEYDOWN && (data & (1L << 30)));
    if (msg == WM_KEYUP || msg == WM_SYSKEYUP) {
        enterHandled = false;
        forwardedOriginal = false;
    }
    return consume;
}
bool routeKey(const Frame &f, const Field &field, UINT msg, LPARAM data, bool rightShift) {
    if (enterHandled || forwardedOriginal)
        return heldReturn(msg, data);
    if (msg != WM_KEYDOWN || (data & (1L << 29)))
        return false;
    const bool repeat = (data & (1L << 30)) != 0;
    if (field.hosted() || (field.dialog && !dialogViaKeys)) {
        // Let the host choose the destination and deliver the original key.
        forwardedOriginal = rightShift && !repeat && field.edit && (!field.hosted() || room::submit) &&
            draftBody(field.value(), field.dialog) != std::string::npos;
        return false;
    }
    enterHandled = true;
    if (routeEnter(f, field, rightShift, repeat))
        return true;
    enterHandled = false;
    return false;
}
bool filterReturn(UINT msg, WPARAM key, LPARAM data) {
    if (msg < WM_KEYFIRST || msg > WM_KEYLAST || key != VK_RETURN || submitting)
        return false;
    if (room::pendingInsert.owner)
        room::pendingInsert = {};
    if (enterHandled || forwardedOriginal)
        return heldReturn(msg, data);
    // WH_KEYBOARD reports the Alt context in bit 29 before WM_SYSKEYDOWN.
    if (msg != WM_KEYDOWN || (data & (1L << 29)))
        return false;
    auto f = current();
    if (!f || !f->mode || (f->flags & 16))
        return false;
    return routeKey(*f, active(f->flags), msg, data, rightShiftHeld());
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
        // A host may have eaten the last key-up.
        if (!released && !(data & (1L << 30))) {
            forwardedOriginal = false;
            enterHandled = false;
        }
        if ((enterHandled || forwardedOriginal || focus == attached || IsChild(attached, focus)) &&
            filterReturn(released ? WM_KEYUP : WM_KEYDOWN, key, data)) {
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
        forwardedOriginal = false;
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
        if (msg->hwnd == attached)
            observeHoverInput(msg->message, msg->wParam, GetTickCount64());
        if (msg->wParam == VK_ESCAPE && attached &&
            (msg->hwnd == attached || IsChild(attached, msg->hwnd)) &&
            consumeEscape(msg->message, msg->wParam, msg->lParam)) {
            msg->message = WM_NULL;
        } else if (msg->hwnd == attached && msg->wParam == VK_RETURN && msg->message >= WM_KEYFIRST &&
            msg->message <= WM_KEYLAST && filterReturn(msg->message, msg->wParam, msg->lParam)) {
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
    observeHoverInput(msg, key, GetTickCount64());
    if (msg == WM_KEYDOWN && (key == VK_ESCAPE || key == VK_F6 || key == VK_RETURN))
        room::pendingInsert = {};
    if (msg == WM_KILLFOCUS || msg == WM_NCDESTROY || msg == WM_CANCELMODE ||
        (msg == WM_ACTIVATEAPP && !key)) {
        draft.enterUntil = 0;
        draft.editWhenReady = false;
        room::pendingInsert = {};
        room::cancelEdit();
        cancelPendingReply();
        enterHandled = false;
        arrowDown = false;
        escapeHeld = false;
        forwardedOriginal = false;
    }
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
    if (msg == WM_INPUT && !wheelQueue && settingsVisible.load() && GetForegroundWindow() == hwnd)
        readWheel(data);
    if (msg == WM_MOUSEWHEEL && settingsVisible.load()) {
        scrollDelta.fetch_add(GET_WHEEL_DELTA_WPARAM(key));
        return true;
    }
    return filterReturn(msg, key, data);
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
    if (msg == WM_CHAR && key >= 128 && key <= 255 && settingsVisible.load()) {
        char byte = char(key);
        wchar_t ch{};
        if (MultiByteToWideChar(CP_ACP, 0, &byte, 1, &ch, 1) && onlineKeyboard(msg, ch))
            return 0;
    }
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
    listenEnter(outgoingEnabled && (enterHandled || forwardedOriginal || active(f->flags).edit));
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
extern "C" bool st_check_echo() {
    int calls = 0;
    auto dispatch = [&](const char *wire, bool accepted) {
        RpcStream packet;
        composeRpc(packet, "", 1, wire);
        submitChat({translation_epoch(), "sent", "original"}, true, [&] {
            forwardChat(packet, 3, [&] { ++calls; return accepted; });
        });
    };
    dispatch("sent", false);
    dispatch("/command", true);
    dispatch("sent", true);
    dispatch("edited", true);
    submitChat({translation_epoch(), "fallback", "source"}, true, [] {});
    return !chatSend && calls == 4;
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
        finishReply(reply, DraftResult::Preview, "partial", out) != ReplyAction::Wait ||
        finishReply(reply, DraftResult::Final, "/help", out) != ReplyAction::Cancel ||
        finishReply(reply, DraftResult::Final, "final", out) != ReplyAction::Send ||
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
// An explicit provider request can take longer than the local preview
// grace period. Edits, focus loss and settings still cancel the action.
static bool submitWhenReady(const Frame &f, const Field &field, const std::string &value) {
    if (!draft.enterUntil || draft.state != DraftState::Ready ||
        (!draft.finalRequested && GetTickCount64() > draft.enterUntil))
        return false;
    submit(field, f, value);
    return true;
}
bool room::canInsert() {
    const auto f = current();
    return inputBase && f && f->profile == pendingInsert.profile && pendingInsert.owner &&
           pendingInsert.owner == get<void *>(inputBase, api.input) &&
           get<int>(pendingInsert.owner, 0x14e0) && !get<int>(get<void *>(inputBase, api.dialog), 40) &&
           attached && GetForegroundWindow() == attached && GetTickCount64() < pendingInsert.until;
}

static InsertResult fillEmptyChat(const Field &field, const std::string &text) {
    if (field.dialog || field.hosted() || !field.edit)
        return InsertResult::Unavailable;
    // Field::value() deliberately hides credentials. Check only emptiness,
    // so a hidden password or an undecodable draft can never be overwritten.
    const auto buffer = get<const wchar_t *>(field.edit, 0x4d);
    if (!buffer)
        return InsertResult::Unavailable;
    if (*buffer)
        return InsertResult::Occupied;
    if (inputBase && api.focus)
        reinterpret_cast<void(__stdcall *)(void *)>(inputBase + api.focus)(field.edit);
    if (inputBase && !(active(256) == field))
        return InsertResult::Unavailable;
    const auto focused = get<const wchar_t *>(field.edit, 0x4d);
    if (!focused)
        return InsertResult::Unavailable;
    if (*focused)
        return InsertResult::Occupied;
    return field.set(text) ? InsertResult::Inserted : InsertResult::Unavailable;
}

InsertResult insertChatCommand(const std::string &name, unsigned profile) {
    const auto f = current();
    if (!inputBase || !api.input || !api.dialog || !attached || GetForegroundWindow() != attached ||
        !f || f->profile != profile || name.size() < 2 || name.size() > 64 || name.front() != '/' ||
        name.find_first_of(" \t\r\n") != std::string::npos)
        return InsertResult::Unavailable;
    if (get<int>(get<void *>(inputBase, api.dialog), 40))
        return InsertResult::Dialog;
    auto input = get<void *>(inputBase, api.input);
    const bool opening = !get<int>(input, 0x14e0);
    if (!input || (opening && !api.open) ||
        (room::widget ? (!(room::event && room::set) && !(opening && room::assign))
                      : (!api.setWide || !api.caret || !api.focus)))
        return InsertResult::Unavailable;
    if (opening) {
        handOffMenuCursor(true);
        reinterpret_cast<Process>(inputBase + api.open)(input);
    }
    if (get<void *>(inputBase, api.input) != input || !get<int>(input, 0x14e0) ||
        get<int>(get<void *>(inputBase, api.dialog), 40))
        return InsertResult::Unavailable;
    const auto text = name + " ";
    if (room::widget) {
        room::pendingInsert = {text, input, profile, GetTickCount64() + 750, opening};
    } else {
        auto result = fillEmptyChat(active(256), text);
        if (result != InsertResult::Inserted)
            return result;
    }
    handOffMenuCursor(false);
    clear();
    cancelPendingReply();
    return InsertResult::Inserted;
}

void updateDraft(const Frame &f, bool focused, bool settings) {
    if (room::pendingInsert.owner && (settings || !focused || !room::canInsert()))
        room::finishInsert(false);
    if (rpcOriginal) {
        rpcThread = GetCurrentThreadId();
        if (pumpReply(f, focused && !settings))
            return;
    }
    // Keep the draft visible, but never complete a queued send behind settings.
    if (settings) {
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
    const bool editing = editingField(f, field, value);
    if (draftBody(value, field.dialog) == std::string::npos) {
        clear();
        return;
    }
    if (!editing) request(field, f, value, false);
    if (draft.editWhenReady && draft.state == DraftState::Ready) {
        draft.editWhenReady = false;
        editDraft();
        return;
    }
    if (submitWhenReady(f, field, value))
        return;
    if (value != draft.errorValue)
        draft.error = 0;
    auto panel = get<void *>(field.owner, field.dialog ? 28 : 4);
    // Room editors mirror their final screen rectangle to the client control.
    auto geometry = field.hosted() ? get<void *>(field.owner, 8) : field.edit;
    if (!geometry)
        return;
    int x = get<int>(panel, 0x116) + get<int>(geometry, 8);
    // Chat follows the field. Dialog replies also need the button row.
    int y = get<int>(panel, 0x11a) + get<int>(geometry, 12) + get<int>(geometry, 20) + 5;
    const bool encodingError = draft.error == -4;
    const bool lengthError = draft.error == -3;
    hint = {draft.state == DraftState::UseField ? draft.source : draft.translated,
            draft.error && !encodingError && !lengthError ? draft.error : static_cast<int>(draft.state),
            x,
            y,
            get<int>(geometry, 16),
            draft.started,
            field.dialog,
            field.hosted() ? (room::event && room::set) : (api.focus && api.setWide && api.caret),
            !field.hosted() || (room::submit && room::assign), encodingError, lengthError};
    if (field.dialog) {
        const int left = get<int>(panel, 0x116), top = get<int>(panel, 0x11a);
        const int width = get<int>(panel, 0x11e), height = get<int>(panel, 0x122);
        if (left >= -32768 && left <= 32768 && top >= -32768 && top <= 32768 &&
            width > 0 && width <= 32768 && height > 0 && height <= 32768 &&
            left <= x && x < left + width && top < y && top + height >= y - 5)
            hint.panel = {left, top, left + width, top + height};
    }
}
static void beginEdit() {
    draft.state = DraftState::UseField;
    draft.enterUntil = 0;
    draft.error = 0;
}
// Do not bypass translation until the room confirms the requested revision.
void room::acceptEdit(room::Text *value) {
    if (draft.state == DraftState::Ready && draft.field.hosted() && draft.field.edit == value &&
        draft.epoch == editEpoch && draft.source == expected && draft.translated == edit) {
        beginEdit();
        chat_event(1u << 31);
    }
}
void editDraft() {
    auto f = current();
    if (!f || draft.epoch != translation_epoch() || draft.page != f->page || draft.mode != f->mode || (f->flags & 16) || draft.state != DraftState::Ready ||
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
    if (!api.focus || !api.setWide || !api.caret)
        return;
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

#include "fixture.inl"

// Outgoing editor discovery is independent of every incoming draw.
static unsigned attachEditor(const compat::Candidate<room::Layout> &candidate) {
    auto owner = candidate.module;
    if (!owner) return 0;
    auto m = candidate.layout.entry;
    auto mask = candidate.mask;
    unsigned active = 0;
    if (mask & 2) {
        room::chatCallback = m[1];
        if (room_attach(m[0], reinterpret_cast<void *>(room::onWidget), reinterpret_cast<void **>(&room::widget))) {
            active |= 2;
            if (mask & 8) {
                room::assign = reinterpret_cast<room::Assign>(m[4]);
                if (room_attach(m[3], reinterpret_cast<void *>(submitRoom), reinterpret_cast<void **>(&room::submit)))
                    active |= 8;
            }
            if (mask & 4) {
                room::set = reinterpret_cast<room::Set>(m[2]);
                if (room_attach(m[1], reinterpret_cast<void *>(room::onEvent), reinterpret_cast<void **>(&room::event)))
                    active |= 4;
            }
        }
    }
    if (!active && !room::widget)
        FreeLibrary(owner);
    return active;
}

// Discover both adapters against the same snapshot before installing either.
// A changed or missing editor must not prevent world text discovery.
extern "C" unsigned renderer_start(unsigned *world, unsigned *failure) {
    compat::Candidate<room::Layout> editor;
    compat::Candidate<room::engine::Layout> engines[room::engine::capacity]{};
    unsigned count = 0;
    MEMORY_BASIC_INFORMATION self{};
    VirtualQuery(reinterpret_cast<const void *>(&renderer_start), &self, sizeof self);
    compat::Candidate<world_text::Path> text;
    *failure = *world = 0;
    if (!compat::modules([&](HMODULE image) {
        if (image == self.AllocationBase) return;
        if (!editor.ambiguous) {
            room::Layout layout{};
            if (room::identify(image, layout))
                editor.offer(image, layout, editorCapabilities(layout.bits()));
        }
        if (count < std::size(engines)) {
            room::engine::Layout layout{};
            if (room::engine::identify(image, layout)) {
                engines[count].offer(image, layout, 1);
                if (engines[count].module) ++count;
            }
        }
        if (!text.ambiguous) {
            world_text::Path path{};
            auto mask = world_text::resolve(image, path, *failure);
            text.offer(image, path, mask);
        }
    })) {
        *failure = 32;
        return 0;
    }
    // Ambiguous optional adapters stay inactive. All independently
    // verified engines can still match their own history and paint it.
    auto unique = [&](unsigned bit) {
        unsigned found = count;
        for (unsigned i = 0; i < count; ++i) {
            if (!(engines[i].layout.optional & bit)) continue;
            if (found != count) return count;
            found = i;
        }
        return found;
    };
    auto menu = unique(1), fonts = unique(2);
    unsigned active = 0;
    for (unsigned i = 0; i < count; ++i)
        if (room::engine::install(engines[i], i, i == menu, i == fonts) &&
            (engines[i].layout.shape.valid() || room::engine::hosts[i].emit))
            active |= 1 | 16;
    active |= attachEditor(editor);
    *world = attachWorld(text, failure);
    return active;
}
