// Optional outgoing editor. No incoming history is read from the host UI.
#include "../compat.h"
namespace room {
template <unsigned Count> struct Sites {
    void *entry[Count]{};
    unsigned ambiguous = 0;
    unsigned bits() const {
        unsigned mask = 0;
        for (unsigned i = 0; i < Count; ++i)
            if (entry[i])
                mask |= 1u << i;
        return mask & ~ambiguous;
    }
};
using Layout = Sites<5>;

#include "../display/chat_layout.inl"
#include "../display/room_font_layout.inl"
#include "../display/room_fallback.inl"
struct Text {
    union { char local[16]; const char *remote; };
    unsigned length, capacity;
    const char *data() const { return capacity < 16 ? local : remote; }
    bool valid() const { return length <= capacity && length <= 4096 && data() && !data()[length]; }
    // A non-owning temporary only for synchronous editor calls.
    static Text view(const char *s, unsigned n) {
        Text value{};
        value.length = n;
        value.capacity = std::max(15u, n);
        if (n < 16)
            memcpy(value.local, s, n);
        else
            value.remote = s;
        return value;
    }
};
static_assert(sizeof(Text) == 24);
} // namespace room


static constexpr unsigned editorCapabilities(unsigned methods) {
    if ((methods & 3) != 3) return 0;
    return 2u | ((methods & 4) ? 4u : 0u) | ((methods & 24) == 24 ? 8u : 0u);
}
extern "C" unsigned room_layout(HMODULE module, void **sites) {
    room::Layout layout{};
    if (!room::identify(module, layout))
        return 0;
    std::copy(std::begin(layout.entry), std::end(layout.entry), sites);
    return layout.bits();
}
static_assert(editorCapabilities(31) == 14);
static_assert(editorCapabilities(31 - 1) == 0);
static_assert(editorCapabilities(31 - 4) == 10);
static_assert(editorCapabilities(31 - 8) == 6);
static_assert(editorCapabilities(31 - 16) == 6);
extern "C" bool room_attach(void *, void *, void **);
namespace room {
using Widget = int(__cdecl *)(const char *, Text *, unsigned, void *, void *);
using Submit = void(__cdecl *)(unsigned char);
using Assign = Text *(__thiscall *)(Text *, const char *, unsigned);
using Set = int(__cdecl *)(void *, const Text *, unsigned char);
using Event = int(__cdecl *)(unsigned *);
Widget widget;
Submit submit;
Assign assign;
Set set;
Event event;
void *chatCallback;
thread_local Text *editor = nullptr;
thread_local ULONGLONG updated = 0;
thread_local unsigned char route = 0;
thread_local std::string edit, expected;
thread_local unsigned editEpoch;
thread_local bool insideChat = false, editAttempted = false;
// The host owns the editor. Only its input widget may apply a pending insert.
struct CommandInsert {
    std::string text;
    void *owner = nullptr;
    unsigned profile = 0;
    ULONGLONG until = 0;
    bool opening = false;
};
thread_local CommandInsert pendingInsert;
static bool canInsert();
static void finishInsert(bool success) {
    pendingInsert = {};
    if (!success) {
        replyStatus = ReplyStatus::InsertFailed;
        replySince = GetTickCount64();
    }
}
static void acceptEdit(Text *value);
static void cancelEdit() {
    edit.clear();
    expected.clear();
    editAttempted = false;
}
static void finishEdit(Text *value) {
    if (editAttempted && value && value == editor && editEpoch == translation_epoch() &&
        value->valid() && value->length == edit.size() && !memcmp(value->data(), edit.data(), edit.size()))
        acceptEdit(value);
    cancelEdit();
}
static bool ready() {
    return editor && updated && GetTickCount64() - updated < 250;
}
static void forget() {
    editor = nullptr;
    updated = 0;
    cancelEdit();
}
static int __cdecl onWidget(const char *label, Text *value, unsigned flags, void *callback, void *context) {
    if (callback != chatCallback || !label || strcmp(label, "###input"))
        return widget(label, value, flags, callback, context);
    if (!edit.empty() && (value != editor || editEpoch != translation_epoch()))
        cancelEdit();
    const bool inserting = pendingInsert.owner && canInsert();
    if (inserting) {
        if (!value || !value->valid() || value->length) {
            finishInsert(false);
        } else if (pendingInsert.opening && assign) {
            // Seed a fresh widget before it takes its initial text snapshot.
            assign(value, pendingInsert.text.c_str(), unsigned(pendingInsert.text.size()));
        }
    }
    insideChat = true;
    int result = widget(label, value, flags, callback, context);
    insideChat = false;
    if (inserting && pendingInsert.owner && value && value->valid() && value->length)
        finishInsert(value->length == pendingInsert.text.size() &&
                     !memcmp(value->data(), pendingInsert.text.data(), value->length));
    auto f = current();
    if (f && f->mode && (f->flags & 272) == 256 && value && value->valid()) {
        finishEdit(value);
        editor = value;
        updated = GetTickCount64();
        chat_event(1u << 29);
    } else
        forget();
    return result;
}
static int __cdecl onEvent(unsigned *data) {
    int result = event(data);
    if (insideChat && pendingInsert.owner && set && data && *data == 256 && canInsert()) {
        // A keystroke between the menu click and this event takes priority.
        if (data[5] && !data[6]) {
            auto text = Text::view(pendingInsert.text.c_str(), unsigned(pendingInsert.text.size()));
            set(data, &text, 0);
        }
        return result;
    }
    if (insideChat && !editAttempted && !edit.empty() && data && *data == 256) {
        auto buffer = reinterpret_cast<const char *>(data[5]);
        if (editEpoch == translation_epoch() && buffer && data[6] == expected.size() &&
            !memcmp(buffer, expected.data(), expected.size())) {
            auto value = Text::view(edit.c_str(), unsigned(edit.size()));
            editAttempted = true;
            set(data, &value, 0);
        } else {
            cancelEdit();
        }
    }
    return result;
}
}
