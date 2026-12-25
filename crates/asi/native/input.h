#pragma once
#include "ui.h"
inline unsigned char *inputBase = nullptr;
struct DraftHint {
    std::string text;
    int state = 0; // 1 pending, 2 ready, 3 editing, negative failure
    int x = 0, y = 0, width = 0;
    ULONGLONG since = 0;
    bool dialog = false;
    bool canEdit = true, canSubmit = true;
};
inline DraftHint hint;
void updateDraft(const Frame &, bool, bool);
void editDraft();
void *inputCallback(unsigned);
void afterChat();
bool testDraft();

inline std::string testedTranslation;

void bindChatKeys(HWND);

inline std::atomic<bool> settingsVisible{false};
int takeListWheel();
void testListWheel(HWND);

inline RECT editButton{};
bool testEditClick(HWND);

void updateWheel(bool visible);

void restoreMenuCursor();
