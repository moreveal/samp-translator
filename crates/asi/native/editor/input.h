#pragma once
#include "../menu/ui.h"
inline unsigned char *inputBase = nullptr;
struct DraftHint {
    std::string text;
    int state = 0; // 1 pending, 2 ready, 3 editing, negative failure
    int x = 0, y = 0, width = 0;
    ULONGLONG since = 0;
    bool dialog = false;
    bool canEdit = true, canSubmit = true;
    bool encodingError = false, lengthError = false;
    RECT panel{};
};
inline DraftHint hint;
enum class ReplyStatus { Idle, Translating, Sent, Cancelled, Failed, InsertFailed };
inline thread_local ReplyStatus replyStatus = ReplyStatus::Idle;
inline thread_local ULONGLONG replySince = 0;
void updateDraft(const Frame &, bool, bool);
void editDraft();
enum class InsertResult { Inserted, Occupied, Dialog, Unavailable };
InsertResult insertChatCommand(const std::string &name, unsigned profile);
void handOffMenuCursor(bool opening);
void *inputCallback(unsigned);
void afterChat();
void room_refresh_fonts();
void room_frame();
namespace room::engine { void advance(); }
bool testDraft();

inline std::string testedTranslation;
inline std::string testedCommandSource, testedCommand;

void bindChatKeys(HWND);

inline std::atomic<bool> settingsVisible{false};
inline std::atomic<bool> settingsCloseRequested{false};
int takeListWheel();
void testListWheel(HWND);

inline RECT editButton{};
bool testEditClick(HWND);

void updateWheel(bool visible);

void restoreMenuCursor();
