// RakClient::RPC(BitStream*). Only the synchronous call borrows a stream.
// The client uses a packed 17-byte header followed by 256 inline bytes.
extern "C" bool st_end_scene(void *, void *, void **);
extern "C" unsigned decode_reply(unsigned, const char *, unsigned, char *);
extern "C" void chat_sent(unsigned, const char *, unsigned, const char *, unsigned);

// Keep the Unicode pair only for this synchronous submit. A changed packet
// must never restore a draft that no longer corresponds to the wire text.
struct ChatSend {
    unsigned epoch;
    std::string text, original;
    bool observed = false;

    void record(const std::string &sent) const {
        chat_sent(epoch, sent.data(), unsigned(sent.size()), original.data(),
                  sent == text ? unsigned(original.size()) : 0);
    }
};
thread_local ChatSend *chatSend = nullptr;

template<class Send>
void submitChat(ChatSend receipt, bool fallback, Send send) {
    auto previous = chatSend;
    chatSend = &receipt;
    send();
    chatSend = previous;
    // The editor and room callbacks return void on clients without an RPC
    // signal. Never fall back after a rejected or malformed observed packet.
    if (fallback && !receipt.observed && !receipt.text.empty())
        receipt.record(receipt.text);
}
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
    unsigned revision;
    char source[513];
    unsigned length;
    bool queued, closed;
};
thread_local PendingReply pending;
extern "C" unsigned draft_revision();
void replyNotice(ReplyStatus status) {
    replyStatus = status;
    replySince = GetTickCount64();
}
void clearPendingReply() {
    if (pending.client) {
        if (pending.queued && pending.revision == draft_revision())
            cancel_draft();
        pending = {};
    }
}
void cancelPendingReply() {
    if (pending.client) {
        clearPendingReply();
        replyNotice(ReplyStatus::Cancelled);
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
// The packet owns its ID and button after admission. A closed custom
// editor may clear all of CDialog before the next render pass.
bool replyStillValid(PendingReply &p, const Frame &f, void *d) {
    if ((f.flags & (512 | 16)) != 512 || p.profile != f.profile || p.page != f.page ||
        p.mode != f.mode || p.epoch != translation_epoch())
        return false;
    if (!d || !get<int>(d, 40)) {
        p.closed = true;
        return true;
    }
    return !p.closed && d == p.dialog && inputDialog(d, p.header);
}
enum class ReplyAction { Wait, Send, Cancel };
ReplyAction finishReply(const PendingReply &p, DraftResult result, const char *text, RpcStream &translated,
                        int alternative = -1) {
    if (result == DraftResult::Pending || result == DraftResult::Preview)
        return ReplyAction::Wait;
    char bytes[129]{}, rest[4096]{};
    if (result != DraftResult::Final ||
        encode_draft(p.page, text, unsigned(strlen(text)), bytes, rest, true, nullptr, alternative) <= 0)
        return ReplyAction::Cancel;
    composeRpc(translated, p.header, 6, bytes);
    return ReplyAction::Send;
}
void queueReply(PendingReply &p) {
    p.queued = outgoing_route(p.source, p.length,true);
    if (p.queued)
        p.revision = draft_revision();
}
bool advanceReply(const Frame &f, bool enabled, void *d, bool connected, Rpc send) {
    if (!pending.client)
        return false;
    if (!enabled || !connected || !replyStillValid(pending, f, d) ||
        (pending.queued && pending.revision != draft_revision())) {
        cancelPendingReply();
        return false;
    }
    // A cold reverse worker can take longer than the editor Enter window.
    // Wait for its own completion or failure, keeping the captured revision.
    if (!pending.queued) {
        queueReply(pending);
        if (!pending.queued)
            return true;
    }
    char text[4096]{};
    RpcStream translated;
    const auto result = static_cast<DraftResult>(outgoing_result(text, sizeof text));
    auto action = finishReply(pending, result, text, translated, f.outgoingAlternative);
    if (action == ReplyAction::Wait)
        return true;
    auto p = pending;
    if (p.epoch != translation_epoch() || p.revision != draft_revision()) {
        cancelPendingReply();
        return false;
    }
    clearPendingReply();
    if (action == ReplyAction::Cancel) {
        replyNotice(ReplyStatus::Failed);
        return false;
    }
    int id = 62;
    bool accepted = send(p.client, &id, &translated, p.priority, p.reliability, p.channel, p.timestamp);
    replyNotice(accepted ? ReplyStatus::Sent : ReplyStatus::Failed);
    return false;
}
bool pumpReply(const Frame &f, bool enabled) {
    return pending.client && advanceReply(f, enabled, get<void *>(inputBase, api.dialog),
                                          currentClient(pending.client), rpcOriginal);
}
template<class Send>
bool forwardChat(const RpcStream &s, int page, Send send) {
    auto receipt = chatSend;
    if (receipt)
        receipt->observed = true;
    const unsigned epoch = translation_epoch();
    char text[513]{};
    unsigned n = page >= 0 && packetSize(s, 1)
        ? decode_reply(page, s.data + 1, s.bits / 8 - 1, text) : 0;
    bool accepted = send();
    if (accepted && n) {
        if (receipt)
            receipt->record(std::string(text, n));
        else
            chat_sent(epoch, text, n, nullptr, 0);
    }
    return accepted;
}
bool __fastcall outgoingRpc(void *client, void *, int *id, RpcStream *stream,
                            int priority, int reliability, char channel, bool timestamp) {
    auto forward = [&](RpcStream *s) {
        auto send = [&] { return rpcOriginal(client, id, s, priority, reliability, channel, timestamp); };
        if (!id || *id != 101 || !s)
            return send();
        auto f = current();
        bool enabled = f && f->mode && !(f->flags & 16) && (chatSend || currentClient(client));
        return forwardChat(*s, enabled ? f->page : -1, send);
    };
    if (!id || !stream || (*id != 101 && *id != 62))
        return forward(stream);
    if (submitting) {
        RpcStream translated;
        if (!replaceRpc(*submitting, *id, *stream, translated))
            return forward(stream);
        return submitting->epoch == translation_epoch() && forward(&translated);
    }
    if (*id != 62)
        return forward(stream);
    if (GetCurrentThreadId() != rpcThread || !inputBase)
        return forward(stream);
    cancelPendingReply();
    auto f = current();
    auto d = get<void *>(inputBase, api.dialog);
    if (!f || !f->mode || (f->flags & (512 | 16)) != 512 || settingsVisible.load() ||
        (GetKeyState(VK_MENU) & 0x8000) || !replyPacket(d, *stream) || !currentClient(client))
        return forward(stream);
    char raw[513]{};
    unsigned n = decode_reply(f->page, stream->data + 6, stream->bits / 8 - 6, raw);
    if (!n || nativeInput(std::string(raw, n)) || (draft.state == DraftState::UseField && draft.field.owner == d && draft.field.id == get<unsigned>(d, 48)))
        return forward(stream);
    clear();
    auto epoch = translation_epoch();
    pending = {client, d, epoch, f->profile, f->page, f->mode, priority, reliability,
               channel, timestamp};
    pending.closed = !get<int>(d, 40);
    memcpy(pending.header, stream->data, 6);
    memcpy(pending.source, raw, n);
    pending.length = n;
    queueReply(pending);
    replyNotice(ReplyStatus::Translating);
    return true;
}
