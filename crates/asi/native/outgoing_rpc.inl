// RakClient::RPC(BitStream*). Only the synchronous call borrows a stream.
// The client uses a packed 17-byte header followed by 256 inline bytes.
extern "C" bool st_end_scene(void *, void *, void **);
extern "C" unsigned decode_reply(unsigned, const char *, unsigned, char *);
struct RpcStream {
    unsigned bits = 0, capacity = 2048, cursor = 0;
    char *data = storage;
    bool owns = true;
    char storage[256]{};
};
static_assert(offsetof(RpcStream, storage) == 17);
using Rpc = bool(__thiscall *)(void *, int *, RpcStream *, int, int, char, bool);
Rpc rpcOriginal = nullptr;
size_t netSlot, rpcOffset;
std::atomic<DWORD> rpcThread{0};

std::string nativeBytes(const std::string &value) {
    wchar_t wide[1025];
    char bytes[2048];
    int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value.data(), int(value.size()), wide, 1025);
    int size = n ? WideCharToMultiByte(CP_ACP, 0, wide, n, bytes, sizeof bytes, nullptr, nullptr) : 0;
    return {bytes, size_t(size)};
}
bool packetSize(const RpcStream &s, unsigned prefix) {
    if (!s.data || s.cursor || s.bits > s.capacity || s.bits % 8 ||
        s.bits <= prefix * 8 || s.bits > (prefix + 128) * 8)
        return false;
    return static_cast<unsigned char>(s.data[prefix - 1]) == s.bits / 8 - prefix;
}
void composeRpc(RpcStream &out, const char *header, unsigned prefix, const char *text) {
    auto length = unsigned(strlen(text));
    memcpy(out.data, header, prefix - 1);
    out.data[prefix - 1] = char(length);
    memcpy(out.data + prefix, text, length);
    out.bits = (prefix + length) * 8;
}
bool matchesReply(const char *data, unsigned id) {
    unsigned short actual;
    memcpy(&actual, data, sizeof actual);
    return actual == id && data[2] == 1;
}
bool replaceRpc(Submit &sub, int id, const RpcStream &in, RpcStream &out) {
    unsigned prefix = sub.dialog ? 6 : 1;
    if (!sub.packet || sub.consumed || id != (sub.dialog ? 62 : 101) ||
        !packetSize(in, prefix) || (sub.dialog && !matchesReply(in.data, sub.id)) ||
        sub.source.size() != in.bits / 8 - prefix ||
        memcmp(in.data + prefix, sub.source.data(), sub.source.size()))
        return false;
    sub.consumed = true;
    composeRpc(out, in.data, prefix, sub.bytes);
    return true;
}

// Only the game thread owns the pending reply. Never retain a borrowed
// BitStream or send to an object that has left the current connection.
struct PendingReply {
    void *client = nullptr, *dialog = nullptr;
    unsigned epoch, profile;
    int page, mode, priority, reliability;
    char channel;
    bool timestamp;
    char header[6];
    ULONGLONG deadline;
    char source[513];
    unsigned length;
    bool queued;
};
thread_local PendingReply pending;
void cancelPendingReply() {
    if (pending.client) {
        if (pending.queued)
            cancel_draft();
        pending = {};
    }
}
bool currentClient(void *client) {
    void *net = nullptr, *live = nullptr;
    return rpcOffset <= 969 &&
        ReadProcessMemory(GetCurrentProcess(), reinterpret_cast<void *>(netSlot), &net, sizeof net, nullptr) &&
        net && ReadProcessMemory(GetCurrentProcess(), static_cast<char *>(net) + rpcOffset, &live, sizeof live, nullptr)
        && live == client;
}
bool inputDialog(void *d, const char *header) {
    return d && get<int>(d, 44) == 1 && matchesReply(header, get<unsigned>(d, 48));
}
// Custom editors can hide the dialog before dispatch. The last style and
// ID still identify the response even when the visibility flag is clear.
bool replyPacket(void *d, const RpcStream &stream) {
    return d && get<int>(d, 44) == 1 && packetSize(stream, 6) && inputDialog(d, stream.data);
}
bool sameReply(const PendingReply &p, const Frame &f, void *d, ULONGLONG now) {
    return (f.flags & (512 | 16)) == 512 && p.epoch == translation_epoch() &&
        p.profile == f.profile && p.page == f.page && p.mode == f.mode &&
        d == p.dialog && inputDialog(d, p.header) && now <= p.deadline;
}
enum class ReplyAction { Wait, Send, Cancel };
ReplyAction finishReply(const PendingReply &p, int result, const char *text, RpcStream &translated) {
    if (result == 0 || result == 2)
        return ReplyAction::Wait;
    char bytes[129]{}, rest[4096]{};
    if (result != 1 || encode_draft(p.page, text, unsigned(strlen(text)), bytes, rest, true) <= 0)
        return ReplyAction::Cancel;
    composeRpc(translated, p.header, 6, bytes);
    return ReplyAction::Send;
}
bool pumpReply(const Frame &f, bool enabled) {
    if (!pending.client)
        return false;
    auto d = get<void *>(inputBase, api.dialog);
    if (!enabled || !currentClient(pending.client) || !sameReply(pending, f, d, GetTickCount64())) {
        cancelPendingReply();
        return false;
    }
    if (!pending.queued) {
        pending.queued = outgoing(pending.source, pending.length);
        if (!pending.queued)
            return true;
    }
    char text[4096]{};
    RpcStream translated;
    auto action = finishReply(pending, outgoing_result(text, sizeof text), text, translated);
    if (action == ReplyAction::Wait)
        return true;
    auto p = pending;
    cancelPendingReply();
    if (action == ReplyAction::Send && p.epoch == translation_epoch()) {
        int id = 62;
        rpcOriginal(p.client, &id, &translated, p.priority, p.reliability, p.channel, p.timestamp);
    }
    return false;
}
bool __fastcall outgoingRpc(void *client, void *, int *id, RpcStream *stream,
                            int priority, int reliability, char channel, bool timestamp) {
    auto forward = [&](RpcStream *s) {
        return rpcOriginal(client, id, s, priority, reliability, channel, timestamp);
    };
    if (!id || !stream || (*id != 101 && *id != 62))
        return forward(stream);
    if (submitting) {
        RpcStream translated;
        if (!replaceRpc(*submitting, *id, *stream, translated))
            return forward(stream);
        return submitting->epoch == translation_epoch() && forward(&translated);
    }
    if (*id != 62 || GetCurrentThreadId() != rpcThread || !inputBase)
        return forward(stream);
    cancelPendingReply();
    auto f = current();
    auto d = get<void *>(inputBase, api.dialog);
    if (!f || !f->mode || (f->flags & (512 | 16)) != 512 || settingsVisible.load() ||
        (GetKeyState(VK_MENU) & 0x8000) || !replyPacket(d, *stream) || !currentClient(client))
        return forward(stream);
    char raw[513]{};
    unsigned n = decode_reply(f->page, stream->data + 6, stream->bits / 8 - 6, raw);
    if (!n || nativeInput(std::string(raw, n)) || (draft.state == 3 && draft.field.owner == d && draft.field.id == get<unsigned>(d, 48)))
        return forward(stream);
    clear();
    auto epoch = translation_epoch();
    pending = {client, d, epoch, f->profile, f->page, f->mode, priority, reliability,
               channel, timestamp, {}, GetTickCount64() + 1800};
    memcpy(pending.header, stream->data, 6);
    memcpy(pending.source, raw, n);
    pending.length = n;
    pending.queued = outgoing(raw, n);
    return true;
}
