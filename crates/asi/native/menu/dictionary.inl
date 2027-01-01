extern "C" unsigned dictionary_count(unsigned);
extern "C" unsigned dictionary_read(unsigned, unsigned *, const char *,
    void (*)(const char *,const char *,const char *,unsigned));
extern "C" bool dictionary_change(unsigned, unsigned, const char *, const char *, const char *,
                                   unsigned, unsigned, unsigned);
namespace book {
#include "dictionary_style.inl"

struct Row {
    std::string name, category, description;
    unsigned icon = 0;
};
struct Group {
    size_t first, end;
};
enum class Reset { None, Clear, Restore };
struct Page {
    Reset reset = Reset::None;
    unsigned profile = 0, revision = 0, provider = 0, icon = 0, flags = 0;
    bool open = false, editing = false, existing = false, bulk = false, invalid = false;
    bool resetScroll = false, focusName = false;
    int from = 0, to = 0;
    char search[128]{}, name[65]{}, category[97]{}, description[257]{};
    std::vector<Row> rows;
    std::vector<Group> groups;
    std::set<std::string> collapsed, searchCollapsed;
    std::string deleting, renaming, error, requested;
    ULONGLONG errorUntil = 0;
    float scroll = 0, listHeight = 0;
    bool restoreScroll = false;
};
Page state;

void receive(const char *name, const char *category, const char *description, unsigned icon) {
    if (!name) state.rows.clear();
    else state.rows.push_back({name,category,description,icon < IM_ARRAYSIZE(palette) ? icon : 0});
}
void refresh() {
    auto &s = state;
    auto old = s.revision;
    s.flags = dictionary_read(s.profile,&s.revision,s.editing || s.bulk ? "" : s.search,receive);
    if (old == s.revision) return;
    std::sort(s.rows.begin(),s.rows.end(),[](const Row &a,const Row &b){
        return a.category == b.category ? a.name < b.name : a.category < b.category;
    });
    s.groups.clear();
    for (size_t i=0; i<s.rows.size(); ++i) {
        if (!i || s.rows[i-1].category != s.rows[i].category)
            s.groups.push_back({i,i+1});
        else
            s.groups.back().end = i+1;
    }
    // Keep the search bar in place while the results or folded groups change.
    if ((!s.editing && !s.bulk && !*s.search) || !s.listHeight)
        s.listHeight = std::clamp(154.f + 35*s.rows.size() + 43*s.groups.size(), 318.f, 606.f);
}
enum class Change : unsigned { Toggle, Save, Remove, Translate, Cancel, Engine, Apply, Clear, Restore, Rename, Refresh };
bool change(Change op, unsigned mode = 0, unsigned engine = 0) {
    auto &s = state;
    const auto key = op == Change::Remove ? s.deleting.c_str() :
        op == Change::Rename ? s.renaming.c_str() : s.name;
    s.invalid = !dictionary_change(s.profile, unsigned(op), key, s.category, s.description, mode, engine, s.icon);
    return !s.invalid;
}
void close() {
    if (state.bulk) change(Change::Cancel);
    state = {};
}
void backToList() {
    if (state.bulk) change(Change::Cancel);
    state.editing = state.bulk = state.invalid = false;
    state.renaming.clear();
    state.revision = 0;
    state.restoreScroll = true;
}
void escape() {
    if (ImGui::GetCurrentContext()->OpenPopupStack.Size) {
        ImGui::ClosePopupToLevel(0,true);
        state.deleting.clear();
        state.reset = Reset::None;
    } else if (state.editing || state.bulk) {
        backToList();
    } else close();
}
void edit(const Row &r) {
    auto &s = state;
    s.editing = true;
    s.existing = !r.name.empty();
    s.focusName = !s.existing;
    s.revision = 0;
    s.invalid = false;
    s.icon = r.icon;
    strcpy_s(s.name,r.name.c_str());
    strcpy_s(s.category,r.category.c_str());
    strcpy_s(s.description,r.description.c_str());
}
void openTranslation() {
    state.bulk = true;
    state.revision = 0;
    state.from = src;
    state.to = dst;
    state.provider = 0;
    change(Change::Cancel);
}
const char *cancelLabel() { return tr("Отмена","Cancel","Скасувати","取消"); }
const char *backLabel() { return tr("Назад","Back","Назад","返回"); }
const char *removeLabel() { return tr("Удалить","Delete","Видалити","删除"); }
const char *editLabel() { return tr("Изменить","Edit","Змінити","编辑"); }
const char *categoryLabel() { return tr("Категория","Category","Категорія","分类"); }
const char *renameLabel() { return bookTitles[4][textLocale]; }
const char *insertLabel() {
    return tr("Нажмите на команду, чтобы вставить её в чат","Click a command to insert it in chat",
              "Натисніть команду, щоб вставити її в чат","点击命令填入聊天框");
}
const char *learnLabel() {
    return tr("Автосбор","Auto-collect","Автозбір","自动收集");
}
const char *learnHelp() {
    return tr("Новые команды из чата, диалогов и надписей отправляются в LLM вместе с текстом вокруг них. Работает и без перевода. Возможна плата.",
              "New commands from chat, dialogs and on-screen text go to an LLM with surrounding text, even when translation is off. Charges may apply.",
              "Нові команди з чату, діалогів і написів надходять до LLM разом із контекстом, навіть без перекладу. Можлива оплата.",
              "聊天、对话框和屏幕上的新命令及其上下文会发送给语言模型，即使关闭翻译也会收集。可能收费。");
}
void insert(const std::string &name) {
    auto &s = state;
    switch (insertChatCommand(name,s.profile)) {
    case InsertResult::Inserted:
        menu = false;
        break;
    case InsertResult::Dialog:
        s.error = tr("Сначала закройте диалог","Close the dialog first",
                     "Спершу закрийте діалог","请先关闭对话框");
        break;
    case InsertResult::Occupied:
        s.error = tr("В чате уже есть текст. Очистите поле и повторите.",
                     "Chat already contains text. Clear it and try again.",
                     "У чаті вже є текст. Очистьте поле й повторіть.","聊天框已有内容，请清空后重试。");
        break;
    case InsertResult::Unavailable:
        s.error = tr("Не удалось открыть ввод. Откройте чат и повторите.",
                     "Input unavailable. Open chat and try again.",
                     "Ввід недоступний. Відкрийте чат і повторіть.","无法输入，请打开聊天后重试。");
        break;
    }
    s.errorUntil = GetTickCount64()+3500;
}

bool enginePicker(unsigned current, bool llmOnly, float width) {
    using namespace ImGui;
    if (llmOnly && !std::any_of(entries,entries+entryCount,[](const HubEntry &e){return languageModel(e.kind);})) {
        TextWrapped("%s",tr("Добавьте LLM в «Подключениях»","Add an LLM in Connections",
            "Додайте LLM у підключеннях","请先在连接中添加语言模型"));
        return false;
    }
    if (current && !std::any_of(entries,entries+entryCount,[&](const HubEntry &e){
        return e.slot == current && (!llmOnly || languageModel(e.kind));
    })) {
        current = 0;
        if (!llmOnly) state.provider = 0;
    }
    const char *automatic = tr("Модель чата", "Chat model", "Модель чату", "聊天模型");
    const auto p = GetCursorScreenPos();
    SetNextItemWidth(width);
    const char *selected = llmOnly && !current ? automatic : connectionName(current);
    const bool open = BeginCombo("##engine","",ImGuiComboFlags_NoArrowButton);
    bool changed = false;
    if (open) {
        for (size_t i = 0; i <= entryCount; ++i) {
            unsigned slot = i ? entries[i-1].slot : 0;
            if (i && llmOnly && !languageModel(entries[i-1].kind)) continue;
            PushID(int(slot));
            if (Selectable(llmOnly && !slot ? automatic : connectionName(slot),slot == current)) {
                if (llmOnly) change(Change::Engine,0,slot);
                else state.provider = slot;
                changed = true;
            }
            PopID();
        }
        EndCombo();
    }
    const float mid = p.y+GetFrameHeight()*.5f;
    RenderTextEllipsis(GetWindowDrawList(),{p.x+10,mid-GetFontSize()*.5f},{p.x+width-30,mid+11},
                       p.x+width-30,p.x+width-26,selected,nullptr,nullptr);
    symbol(Icon::Down,p.x+width-15,mid,lilac);
    if (!open && textWidth(selected) > width-40) tip(selected);
    return changed;
}
bool option(const char *id, Icon icon, const char *title, bool danger=false) {
    using namespace ImGui;
    const auto at=GetCursorScreenPos();
    const float h=GetFrameHeight();
    const bool clicked=InvisibleButton(id,{GetContentRegionAvail().x,h});
    if (IsItemHovered())
        GetWindowDrawList()->AddRectFilled(at,GetItemRectMax(),tint(danger ? red : lilac,32),7);
    symbol(icon,at.x+14,at.y+h*.5f,danger ? red : lilac);
    label(at.x+33,at.y+h*.5f,danger ? red : white,title);
    return clicked;
}
void learning(float right, float mid) {
    using namespace ImGui;
    unsigned on = (state.flags >> 1) & 1;
    const float width = textWidth(learnLabel())+45;
    SetCursorScreenPos({right-40-width,mid-12});
    toggleRow(learnLabel(),128,width,&on);
    if (on != ((state.flags>>1)&1)) change(Change::Toggle);
    tip(learnHelp());
    const char *settings = tr("Настройки словаря","Dictionary settings","Налаштування словника","词典设置");
    if (action("##options",{right-30,mid-15},30,30,Icon::Settings,nullptr,Tone::Plain,settings))
        OpenPopup("##learn");
    SetNextWindowPos({right,mid+23},ImGuiCond_Always,{1,0});
    SetNextWindowSize({334,0});
    PushStyleVar(ImGuiStyleVar_ItemSpacing,{8,5});
    if (BeginPopup("##learn")) {
        TextColored(accent,"%s",settings);
        Spacing();
        TextDisabled("%s",tr("LLM для отдельных запросов","LLM for separate requests",
                             "LLM для окремих запитів","独立请求使用的语言模型"));
        enginePicker((state.flags >> 8)&255,true,GetContentRegionAvail().x);
        const auto count=dictionary_count(state.profile);
        if (count || (state.flags&32)) {
            Spacing(); Separator(); Spacing();
        }
        if (!state.groups.empty()) {
            auto &folded=*state.search ? state.searchCollapsed : state.collapsed;
            bool fold=std::any_of(state.groups.begin(),state.groups.end(),[&](Group group) {
                return !folded.count(state.rows[group.first].category);
            });
            if (option("##fold",fold ? Icon::Fold : Icon::Expand,fold ?
                    tr("Свернуть все категории","Collapse all categories","Згорнути всі категорії","折叠所有分类") :
                    tr("Развернуть все категории","Expand all categories","Розгорнути всі категорії","展开所有分类"))) {
                for (auto group : state.groups) {
                    auto &category=state.rows[group.first].category;
                    if (fold) folded.insert(category);
                    else folded.erase(category);
                }
                state.resetScroll=true;
                CloseCurrentPopup();
            }
        }
        if (count && option("##translate-book",Icon::Language,tr("Перевести весь словарь","Translate entire dictionary",
                            "Перекласти весь словник","翻译整个词典"))) {
            CloseCurrentPopup();
            openTranslation();
        }
        if ((state.flags&32) && option("##restore",Icon::Restore,tr("Снова собирать удалённые команды",
                "Allow deleted commands again","Знову збирати видалені команди","允许重新收集已删除的命令"))) {
            CloseCurrentPopup();
            state.reset=Reset::Restore;
        }
        if (count && option("##clear-book",Icon::Trash,tr("Очистить словарь","Clear dictionary",
                "Очистити словник","清空词典"),true)) {
            CloseCurrentPopup();
            state.reset=Reset::Clear;
        }
        EndPopup();
    }
    PopStyleVar();
}

void inputOutline(ImVec2 a, ImVec2 b, bool active) {
    ImGui::GetWindowDrawList()->AddRect(a,b,active ? tint(lilac,220) : tint(lilac,50),8);
}
void search(float x, float y, float w) {
    using namespace ImGui;
    auto &s = state;
    const char *add = tr("Добавить","Add","Додати","添加");
    const float button = std::max(94.f, textWidth(add)+51);
    const float width = w-button-10;
    auto d = GetWindowDrawList();
    const float h = GetFrameHeight(), middle = y+h*.5f;
    d->AddRectFilled({x,y},{x+width,y+h},IM_COL32(36,30,53,255),8);
    symbol(Icon::Search,x+17,middle,soft);
    SetCursorScreenPos({x+23,y});
    SetNextItemWidth(width-52);
    PushStyleColor(ImGuiCol_FrameBg,0u);
    PushStyleColor(ImGuiCol_TextDisabled,soft);
    const bool changed = InputTextWithHint("##find",tr("Поиск по командам и описаниям","Search commands and descriptions",
        "Пошук за командами й описами","搜索命令、分类或描述"),s.search,sizeof s.search);
    const bool active = IsItemActive();
    PopStyleColor(2);
    inputOutline({x,y},{x+width,y+h},active);
    const bool clear = *s.search && action("##clear",{x+width-29,y+2},27,h-4,Icon::Close,
        nullptr,Tone::Plain,tr("Очистить поиск","Clear search","Очистити пошук","清空搜索"));
    if (clear) *s.search=0;
    if (changed || clear) {
        s.searchCollapsed.clear();
        s.resetScroll = true;
        s.revision = 0;
        refresh();
    }
    if (action("##new",{x+w-button,y},button,h,Icon::Plus,add,Tone::Primary))
        edit({});
}
void emptyState(float x,float y,float width,float height,const char *title,const char *body,Icon icon) {
    using namespace ImGui;
    const float cx=x+width*.5f, cy=y+height*.5f-25;
    GetWindowDrawList()->AddCircleFilled({cx,cy},23,tint(lilac,21),40);
    symbol(icon,cx,cy,lilac);
    label(cx-textWidth(title)*.5f,cy+43,white,title);
    label(cx-textWidth(body)*.5f,cy+66,soft,body);
}

bool categoryHeader(const Row &row, unsigned count, float width) {
    using namespace ImGui;
    auto &s = state;
    auto d = GetWindowDrawList();
    const auto p = GetCursorScreenPos();
    const auto &cat = row.category;
    auto &collapsed = *s.search ? s.searchCollapsed : s.collapsed;
    bool folded = collapsed.count(cat) != 0;
    const float tools = s.bulk ? 32.f : 64.f;
    bool toggle = InvisibleButton("##group",{width-tools,36});
    if (IsItemVisible()) {
        const auto next = GetCursorScreenPos();
        const auto color = categoryColor(row.icon,cat);
        const ImVec2 end{p.x+width,p.y+36};
        const float mid = p.y+18;
        gradient(p,end,tint(color,IsItemHovered()?39:22),tint(lilac,14),9);
        symbol(Icon(row.icon),p.x+20,mid,color);
        const auto visual = visualLine(cat.c_str(),int(cat.size()));
        const auto title = visual.empty() ? cat.c_str() : visual.c_str();
        const float maxTitle = width-tools-82;
        const float tx = p.x+39, tw = std::min(maxTitle,textWidth(title));
        RenderTextEllipsis(d,{tx,mid-GetFontSize()*.5f},{tx+maxTitle,mid+11},tx+maxTitle,tx+maxTitle,title,nullptr,nullptr);
        if (tw == maxTitle) tip(title);
        const auto n = std::to_string(count);
        label(end.x-tools-8-textWidth(n.c_str()),mid,soft,n.c_str());
        if (!s.bulk && action("##rename",{end.x-64,mid-15},30,30,Icon::Pencil,nullptr,Tone::Plain,renameLabel())) {
            edit({"",cat,"",row.icon});
            s.renaming = cat;
        }
        toggle |= action("##fold",{end.x-32,mid-15},30,30,folded ? Icon::Right : Icon::Down,nullptr,Tone::Plain);
        SetCursorScreenPos(next);
    }
    if (toggle) {
        folded = !folded;
        if (folded) collapsed.insert(cat);
        else collapsed.erase(cat);
    }
    return !folded;
}
void commandRow(const Row &row,float width,float column,ImU32 color) {
    using namespace ImGui;
    const ImVec2 pos = GetCursorScreenPos();
    const bool review = state.bulk;
    const float commands = column-16, descriptions = width-column-(review ? 20 : 82);
    const float nameHeight = CalcTextSize(row.name.c_str(),nullptr,false,commands).y;
    const float descHeight = CalcTextSize(row.description.c_str(),nullptr,false,descriptions).y;
    const float height = std::max({35.f,nameHeight+15,descHeight+12});
    PushID(row.name.c_str());
    if (review) Dummy({width,height});
    const bool pressed = !review && InvisibleButton("##use",{width-66,height});
    const bool hovered = !review && IsItemHovered();
    const auto next = GetCursorScreenPos();
    if (IsItemVisible()) {
        auto d = GetWindowDrawList();
        const float mid = pos.y+height*.5f;
        const bool hot = !review && IsMouseHoveringRect(pos,{pos.x+width,pos.y+height}) && IsWindowHovered();
        if (hot) d->AddRectFilled(pos,{pos.x+width,pos.y+height},tint(color,17),7);
        const auto cmdWidth = std::min(textWidth(row.name.c_str()),commands);
        const float top = mid-nameHeight*.5f;
        d->AddRectFilled({pos.x+9,top-3},{pos.x+cmdWidth+25,top+nameHeight+3},tint(color,hot ? 49 : 28),6);
        d->AddText(GetFont(),GetFontSize(),{pos.x+17,top},color,row.name.c_str(),nullptr,commands);
        const auto visual = visualLine(row.description.c_str(),int(row.description.size()));
        d->AddText(GetFont(),GetFontSize(),{pos.x+column+12,mid-descHeight*.5f},hovered?white:IM_COL32(228,223,242,255),
                   visual.empty()?row.description.c_str():visual.c_str(),nullptr,descriptions);
        if (pressed) state.requested = row.name;
        if (!review && action("##edit",{pos.x+width-64,mid-15},30,30,Icon::Pencil,nullptr,Tone::Plain,editLabel()))
            edit(row);
        if (!review && action("##delete",{pos.x+width-32,mid-15},30,30,Icon::Trash,nullptr,Tone::Delete,removeLabel()))
            state.deleting = row.name;
        SetCursorScreenPos(next);
    }
    PopID();
}

void list(float x,float y,float width,float height) {
    using namespace ImGui;
    auto &s = state;
    SetCursorScreenPos({x,y});
    PushStyleVar(ImGuiStyleVar_ItemSpacing,{0,0});
    PushStyleVar(ImGuiStyleVar_ScrollbarSize,6);
    if (s.resetScroll || s.restoreScroll) {
        SetNextWindowScroll({0,s.resetScroll ? 0 : s.scroll});
        s.resetScroll = s.restoreScroll = false;
    }
    BeginChild(s.bulk ? "##review" : "##commands",{width,height},false,ImGuiWindowFlags_NoBackground);
    const float w = GetContentRegionAvail().x-(GetScrollMaxY()>0 ? 6 : 0);
    if (s.rows.empty()) {
        const auto a = GetCursorScreenPos();
        if (*s.search)
            emptyState(a.x,a.y,w,height,tr("Ничего не найдено","No matches","Нічого не знайдено","无结果"),
                tr("Попробуйте другой запрос","Try another search","Спробуйте інший запит","请尝试其他关键词"),Icon::Search);
        else
            emptyState(a.x,a.y,w,height,tr("Здесь будут команды сервера","Server commands appear here",
                "Тут будуть команди сервера","服务器命令将显示在这里"),
                tr("Добавьте команду или включите сбор из чата","Add a command or turn on learning from chat",
                "Додайте команду або ввімкніть збір із чату","添加命令或开启聊天收集"),Icon::Book);
    }
    float column = 88;
    for (const auto &row : s.rows) {
        column = std::max(column,textWidth(row.name.c_str())+16);
        if (column>w*.33f) break;
    }
    column = std::min(column,std::floor(w*.33f));
    for (const auto &g : s.groups) {
        auto &row = s.rows[g.first];
        PushID(row.category.c_str());
        if (g.first) Dummy({1,7});
        if (categoryHeader(row,unsigned(g.end-g.first),w)) {
            const auto color = categoryColor(row.icon,row.category);
            for (size_t i=g.first;i<g.end;++i)
                commandRow(s.rows[i],w,column,color);
        }
        PopID();
    }
    if (!s.bulk) s.scroll = GetScrollY();
    EndChild();
    PopStyleVar(2);
}

void selectCategory(const std::string &name) {
    auto &s = state;
    strcpy_s(s.category,name.c_str());
    for (auto group : s.groups) {
        const auto &row = s.rows[group.first];
        if (row.category == name) {
            s.icon = row.icon;
            break;
        }
    }
}
bool categoryInput(float x,float y,float width) {
    using namespace ImGui;
    auto &s = state;
    const auto h = GetFrameHeight(), mid = y+h*.5f;
    const char *help = tr("Значок категории","Category icon","Значок категорії","分类图标");
    auto d = GetWindowDrawList();
    const auto color = categoryColor(s.icon,s.category);
    d->AddRectFilled({x,y},{x+h,y+h},tint(color,31),8);
    SetCursorScreenPos({x,y});
    if (InvisibleButton("##icon",{h,h})) OpenPopup("##icons");
    symbol(Icon(s.icon),x+h*.5f,mid,color);
    if (IsItemHovered()) d->AddRect({x,y},{x+h,y+h},color,8);
    tip(help);
    if (BeginPopup("##icons")) {
        TextColored(accent,"%s",help);
        for (unsigned i=0; i<IM_ARRAYSIZE(palette); ++i) {
            if (i%3) SameLine();
            PushID(int(i));
            const auto a = GetCursorScreenPos();
            if (InvisibleButton("##choose",{36,36})) {
                s.icon = i;
                CloseCurrentPopup();
            }
            const auto tone = categoryColor(i,s.category);
            auto draw = GetWindowDrawList();
            draw->AddRectFilled(a,GetItemRectMax(),tint(tone,IsItemHovered()?60:27),8);
            if (s.icon==i) draw->AddRect(a,GetItemRectMax(),tone,8);
            symbol(Icon(i),a.x+18,a.y+18,tone);
            PopID();
        }
        EndPopup();
    }
    const float left = x+h+7;
    d->AddRectFilled({left,y},{x+width,y+h},GetColorU32(ImGuiCol_FrameBg),8);
    SetCursorScreenPos({left,y});
    const bool rename = !s.renaming.empty();
    SetNextItemWidth(x+width-left-(rename || s.groups.empty()?0:31));
    if (rename && s.focusName) { SetKeyboardFocusHere(); s.focusName=false; }
    PushStyleColor(ImGuiCol_FrameBg,0u);
    bool changed = InputTextWithHint("##category",tr("Выбрать или ввести","Select or type","Вибрати або ввести","选择或输入"),
                                      s.category,sizeof s.category,rename ?
                                      ImGuiInputTextFlags_AutoSelectAll | ImGuiInputTextFlags_EnterReturnsTrue : 0);
    PopStyleColor();
    inputOutline({left,y},{x+width,y+h},IsItemActive());
    if (rename) return changed;
    if (changed) selectCategory(s.category);
    if (!s.groups.empty() && action("##categories",{x+width-31,y+2},29,h-4,Icon::Down,nullptr,Tone::Plain,categoryLabel()))
        OpenPopup("##categories-popup");
    SetNextWindowSizeConstraints({width,0},{width,220});
    if (BeginPopup("##categories-popup")) {
        for (const auto &g : s.groups) {
            auto &row = s.rows[g.first];
            PushID(int(g.first));
            const auto a = GetCursorScreenPos();
            const auto available = GetContentRegionAvail().x;
            if (Selectable("##choose",row.category==s.category,0,{0,24})) {
                selectCategory(row.category);
            }
            auto draw = GetWindowDrawList();
            symbol(Icon(row.icon),a.x+11,a.y+12,categoryColor(row.icon,row.category));
            RenderTextEllipsis(draw,{a.x+28,a.y+3},{a.x+available,a.y+24},a.x+available,a.x+available,
                               row.category.c_str(),nullptr,nullptr);
            if (textWidth(row.category.c_str())>available-28) tip(row.category.c_str());
            PopID();
        }
        EndPopup();
    }
    return false;
}

void categoryEditor(float x,float y,float w,float bottom) {
    using namespace ImGui;
    auto &s = state;
    const auto h = GetFrameHeight();
    label(x,y+7,soft,tr("Название категории","Category name","Назва категорії","分类名称"));
    const bool enter = categoryInput(x,y+22,w);
    std::string name = s.category;
    name.erase(0,name.find_first_not_of(' '));
    name.erase(name.find_last_not_of(' ')+1);
    const bool duplicate = name != s.renaming && std::any_of(s.groups.begin(),s.groups.end(),[&](Group g) {
        return s.rows[g.first].category == name;
    });
    if (duplicate) label(x,bottom-h-17,red,tr("Категория уже есть","Category already exists","Категорія вже існує","该分类已存在"));
    else if (s.invalid) label(x,bottom-h-17,red,tr("Не удалось сохранить","Could not save","Не вдалося зберегти","无法保存"));
    const float button = 139;
    if (action("##cancel-edit",{x+w-2*button-10,bottom-h},button,h,Icon::None,cancelLabel(),Tone::Soft)) {
        backToList();
        return;
    }
    const bool valid = !duplicate && !name.empty();
    BeginDisabled(!valid);
    const bool save = action("##save",{x+w-button,bottom-h},button,h,Icon::Tick,
                             tr("Сохранить","Save","Зберегти","保存"),Tone::Primary);
    EndDisabled();
    if (valid && (enter || save) && change(Change::Rename)) {
        for (auto *folds : {&s.collapsed,&s.searchCollapsed})
            if (folds->erase(s.renaming)) folds->insert(name);
        backToList();
    }
}

void translation(float x, float y, float w, float bottom) {
    using namespace ImGui;
    auto &s = state;
    const float h=GetFrameHeight(), half=(w-32)*.5f, button=139;
    const bool busy=s.flags&8, ready=s.flags&16, failed=s.invalid || (s.flags&4);
    unsigned pair=0;
    if (ready) {
        label(x,y+9,lilac,tr("Проверьте перевод перед заменой","Review before replacing saved text",
                             "Перевірте переклад перед заміною","替换前请检查翻译"));
        list(x,y+30,w,bottom-y-h-65);
    } else {
        BeginDisabled(busy);
        SetCursorScreenPos({x,y});
        int next=s.from;
        if (pick("##from",next,languages[textLocale],languageCount,half)) {
            selectLanguage(s.from,s.to,next);
            change(Change::Cancel);
        }
        symbol(Icon::Arrow,x+half+16,y+h*.5f,lilac);
        SetCursorScreenPos({x+half+32,y});
        next=s.to;
        if (pick("##to",next,languages[textLocale],languageCount,half)) {
            selectLanguage(s.to,s.from,next);
            change(Change::Cancel);
        }
        y+=h+10;
        SetCursorScreenPos({x,y});
        if (enginePicker(s.provider,false,w)) change(Change::Cancel);
        EndDisabled();
        for (unsigned i=1;i<IM_ARRAYSIZE(routes);++i)
            if (routes[i].src==s.from && routes[i].dst==s.to) pair=i;
        y+=h+23;
        if (busy) {
            const unsigned progress=s.flags>>16;
            auto number=std::to_string(progress)+"%";
            label(x,y,soft,tr("Перевожу словарь…","Translating…","Перекладаю словник…","正在翻译词典…"));
            label(x+w-textWidth(number.c_str()),y,lilac,number.c_str());
            auto d = GetWindowDrawList();
            d->AddRectFilled({x,y+18},{x+w,y+23},tint(lilac,36),3);
            if (progress) d->AddRectFilled({x,y+18},{x+w*progress/100.f,y+23},lilac,3);
        } else if (!failed) {
            label(x,y,soft,tr("Переведутся все категории и описания. Команды сохранятся.",
                "Translate all categories and descriptions. Keep command names.",
                "Буде перекладено всі категорії й описи. Команди збережуться.","将翻译所有分类和描述，命令保持原样。"));
            label(x,y+22,soft,tr("Перед сохранением можно проверить результат.",
                "Review the result before saving.","Результат можна перевірити перед збереженням.","保存前可查看翻译结果。"));
        }
    }
    if (failed) label(x,bottom-h-18,red,ready ?
        tr("Не удалось сохранить. Проверьте доступ к файлу.","Save failed. Check file access.",
            "Не вдалося зберегти. Перевірте доступ до файлу.","保存失败，请检查文件权限。") :
        tr("Перевод не удался. Проверьте языки и подключение.","Translation failed. Check languages and connection.",
            "Помилка перекладу. Перевірте мови та з’єднання.","翻译失败，请检查语言和连接。"));
    if (action("##cancel-bulk",{x+w-2*button-10,bottom-h},button,h,Icon::None,cancelLabel(),Tone::Soft))
        backToList();
    BeginDisabled(busy || (!ready && !pair));
    if (action("##convert",{x+w-button,bottom-h},button,h,ready ? Icon::Tick : Icon::Language,ready ?
            tr("Применить","Apply","Застосувати","应用") :
            tr("Перевести","Translate","Перекласти","翻译"),Tone::Primary)) {
        if (ready) {
            if (change(Change::Apply)) {
                s.collapsed.clear();
                s.searchCollapsed.clear();
                backToList();
            }
        } else change(Change::Translate,pair,s.provider);
    }
    EndDisabled();
}
void editor(float x,float y,float w,float bottom) {
    using namespace ImGui;
    auto &s = state;
    const auto h = GetFrameHeight();
    const float nameWidth=std::floor(w*.35f), right=x+nameWidth+14;
    label(x,y+7,soft,tr("Команда","Command","Команда","命令"));
    label(right,y+7,soft,categoryLabel());
    y+=22;
    SetCursorScreenPos({x,y});
    if (s.focusName) { SetKeyboardFocusHere(); s.focusName=false; }
    SetNextItemWidth(nameWidth-(s.existing?28:0));
    GetWindowDrawList()->AddRectFilled({x,y},{x+nameWidth,y+h},tint(lilac,27),8);
    PushStyleColor(ImGuiCol_Text,lilac);
    PushStyleColor(ImGuiCol_FrameBg,0u);
    InputTextWithHint("##command","/command",s.name,sizeof s.name,
                      s.existing ? ImGuiInputTextFlags_ReadOnly : ImGuiInputTextFlags_CharsNoBlank);
    PopStyleColor(2);
    inputOutline({x,y},{x+nameWidth,y+h},IsItemActive());
    if (s.existing) {
        symbol(Icon::Lock,x+nameWidth-16,y+h*.5f,quiet);
        if (textWidth(s.name)>nameWidth-48) tip(s.name);
    }
    categoryInput(right,y,x+w-right);
    y+=h+14;
    label(x,y+7,soft,tr("Описание","Description","Опис","描述"));
    y+=22;
    SetCursorScreenPos({x,y});
    SetNextItemWidth(w);
    InputTextWithHint("##description",tr("Что делает команда?","What does the command do?",
         "Що робить команда?","命令有什么作用？"),s.description,sizeof s.description);
    inputOutline({x,y},{x+w,y+h},IsItemActive());
    const bool duplicate = !s.existing && std::any_of(s.rows.begin(),s.rows.end(),[&](const Row &r){return r.name == s.name;});
    const bool invalidName = !s.existing && *s.name && (*s.name!='/' || !s.name[1] || strpbrk(s.name,"()"));
    const char *error = duplicate ? tr("Уже есть в словаре","Already in dictionary","Уже є у словнику","词典中已存在") :
        invalidName ? tr("Введите одну /команду без скобок","Enter one /command without parentheses",
                         "Введіть одну /команду без дужок","请输入一条不带括号的 /命令") :
        s.invalid ? tr("Проверьте команду и поля","Check the command and fields","Перевірте команду й поля","请检查命令与字段") :
        (s.flags & 4) ? tr("Ошибка. Проверьте подключение и доступ к файлу.","Check the connection and file access.",
                           "Перевірте з’єднання та доступ до файлу.","请检查连接和文件权限。") : nullptr;
    if (error) label(x,bottom-h-14,red,error);
    const float button = 139;
    if (s.existing && w >= 2*button+172 &&
        action("##refresh-entry",{x,bottom-h},152,h,Icon::None,
               tr("Обновить из помощи","Refresh from help","Оновити з довідки","从帮助更新"),Tone::Soft)
        && change(Change::Refresh))
        backToList();
    if (action("##cancel-edit",{x+w-2*button-10,bottom-h},button,h,Icon::None,cancelLabel(),Tone::Soft))
        backToList();
    BeginDisabled(duplicate || invalidName || !*s.name || !*s.category || !*s.description);
    if (action("##save",{x+w-button,bottom-h},button,h,Icon::Tick,
               tr("Сохранить","Save","Зберегти","保存"),Tone::Primary) && change(Change::Save)) {
        s.collapsed.erase(s.category);
        if (!s.existing) { s.search[0]=0; s.resetScroll=true; }
        backToList();
    }
    EndDisabled();
}
void confirmDelete() {
    using namespace ImGui;
    auto &s = state;
    if (s.deleting.empty() && s.reset==Reset::None) return;
    if (!IsPopupOpen("##confirm-delete")) OpenPopup("##confirm-delete");
    SetNextWindowPos({GetIO().DisplaySize.x*.5f,GetIO().DisplaySize.y*.5f},ImGuiCond_Always,{.5f,.5f});
    SetNextWindowSize({337,0});
    PushStyleVar(ImGuiStyleVar_WindowPadding,{16,16});
    PushStyleVar(ImGuiStyleVar_ItemSpacing,{9,12});
    if (BeginPopupModal("##confirm-delete",nullptr,ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_AlwaysAutoResize |
                        ImGuiWindowFlags_NoSavedSettings)) {
        const bool clear=s.reset==Reset::Clear, restore=s.reset==Reset::Restore;
        if (clear) {
            TextColored(ImVec4(1,.63f,.73f,1),"%s",tr("Очистить словарь?","Clear dictionary?",
                "Очистити словник?","清空词典？"));
            TextWrapped("%s %u",tr("Команд на этом сервере —","Commands on this server —",
                "Команд на цьому сервері —","此服务器的命令数"),dictionary_count(s.profile));
            TextWrapped("%s",tr("Все записи и исключения этого сервера удалятся. Настройки сохранятся.",
                "All entries and exclusions on this server will be deleted. Settings will stay the same.",
                "Усі записи й винятки цього сервера буде видалено. Налаштування збережуться.",
                "将删除该服务器的所有条目和排除项，保留设置。"));
        } else if (restore) {
            TextColored(accent,"%s",tr("Снять исключения?","Reset exclusions?","Скинути винятки?","重置排除项？"));
            TextWrapped("%s",tr("При автосборе удалённые команды снова смогут добавляться из чата.",
                "Learning can add deleted commands again when they appear in chat.",
                "Під час збору видалені команди знову додаватимуться з чату.","开启收集后，已删除的命令可以从聊天中再次添加。"));
        } else {
            TextColored(ImVec4(1,.63f,.73f,1),"%s",tr("Удалить команду?","Delete command?","Видалити команду?","删除命令？"));
            TextWrapped("%s",s.deleting.c_str());
            TextWrapped("%s",tr("Она больше не будет добавляться из чата.","It will no longer be added from chat.",
                                "Вона більше не додаватиметься з чату.","将不再从聊天中自动添加。"));
        }
        auto p = GetCursorScreenPos();
        const float button = (GetContentRegionAvail().x-10)*.5f, h=GetFrameHeight();
        const bool cancel=action("##cancel",p,button,h,Icon::None,cancelLabel(),Tone::Soft);
        const char *submit=clear ? tr("Очистить","Clear","Очистити","清空") : restore ?
            tr("Разрешить","Allow","Дозволити","允许") : removeLabel();
        const bool remove=action("##remove",{p.x+button+10,p.y},button,h,restore ? Icon::Restore : Icon::Trash,
                                 submit,restore ? Tone::Primary : Tone::Danger);
        if (cancel || remove) {
            if (remove && change(clear ? Change::Clear : restore ? Change::Restore : Change::Remove)) {
                if (clear) {
                    *s.search=0;
                    s.collapsed.clear();
                    s.searchCollapsed.clear();
                    s.resetScroll=true;
                }
                if (s.editing) backToList();
            }
            s.deleting.clear();
            s.reset=Reset::None;
            CloseCurrentPopup();
        }
        EndPopup();
    }
    PopStyleVar(2);
}

void draw() {
    using namespace ImGui;
    auto &s = state;
    entryCount = online_entries(entries,49);
    const bool available = s.flags&1;
    const auto size = GetIO().DisplaySize;
    const float width = std::min(530.f,size.x-16);
    const float height = !available ? 224.f : !s.renaming.empty() ? 207.f : s.editing ? 274.f :
        s.bulk ? (s.flags&16 ? std::min(476.f,size.y-20) : 284.f) :
        std::min(s.listHeight,size.y-20);
    SetNextWindowPos({size.x*.5f,size.y*.5f},ImGuiCond_Always,{.5f,.5f});
    SetNextWindowSize({width,height});
    PushStyleVar(ImGuiStyleVar_WindowPadding,{18,15});
    PushStyleVar(ImGuiStyleVar_FramePadding,{10,8});
    PushStyleVar(ImGuiStyleVar_FrameRounding,8);
    PushStyleVar(ImGuiStyleVar_WindowRounding,16);
    PushStyleColor(ImGuiCol_WindowBg,IM_COL32(22,18,33,255));
    PushStyleColor(ImGuiCol_FrameBg,IM_COL32(37,31,54,255));
    PushStyleColor(ImGuiCol_Border,IM_COL32(79,65,112,255));
    PushStyleColor(ImGuiCol_ModalWindowDimBg,IM_COL32(6,4,14,165));
    Begin("###command-book",nullptr,ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoSavedSettings |
         ImGuiWindowFlags_NoMove | ImGuiWindowFlags_NoScrollWithMouse);
    auto d = GetWindowDrawList();
    const auto top = GetWindowPos();
    const float x=top.x+18, y=top.y+58, w=width-36, mid=top.y+29, bottom=top.y+height;
    // The title strip uses the same purple wash as the main window.
    gradient({top.x+1,top.y+1},{top.x+width-1,y},IM_COL32(52,36,82,255),IM_COL32(32,26,49,255),
             15,ImDrawFlags_RoundCornersTop);
    d->AddLine({top.x+1,y},{top.x+width-1,y},line);
    const bool back = action("##back",{x-5,mid-15},30,30,Icon::Back,nullptr,Tone::Plain,backLabel());
    const char *title=!s.renaming.empty() ? renameLabel() :
        bookTitles[s.bulk ? 3 : s.editing ? (s.existing ? 1 : 2) : 0][textLocale];
    auto face = textLocale==chineseLocale ? GetFont() : heading;
    const auto titleSize = face->CalcTextSizeA(face->FontSize,FLT_MAX,0,title);
    d->AddText(face,face->FontSize,{x+34,mid-titleSize.y*.5f},white,title);
    if (available && !s.editing) {
        const float next = x+44+titleSize.x;
        const auto number = "·  "+std::to_string(s.rows.size());
        if (next+textWidth(number.c_str())+20 < x+w-textWidth(learnLabel())-88)
            label(next,mid,soft,number.c_str());
        if (!s.bulk) learning(x+w,mid);
    } else if (s.editing && s.existing) {
        if (action("##remove-entry",{x+w-30,mid-15},30,30,Icon::Trash,nullptr,Tone::Delete,removeLabel()))
            s.deleting=s.name;
    }
    if (!available) {
        emptyState(x,y,w,bottom-y,title,s.flags&4 ?
            tr("Не удалось прочитать commands.json","Cannot read commands.json","Не вдалося прочитати commands.json","无法读取 commands.json") :
            tr("Подключитесь к серверу","Connect to a server","Підключіться до сервера","请连接服务器"),Icon::Book);
    } else if (s.bulk) {
        translation(x,y+14,w,bottom-16);
    } else if (!s.renaming.empty()) {
        categoryEditor(x,y+14,w,bottom-16);
    } else if (s.editing) {
        editor(x,y+14,w,bottom-16);
    } else {
        search(x,y+14,w);
        const bool failed = s.invalid || (s.flags&4);
        const bool alert = failed || (GetTickCount64()<s.errorUntil && !s.error.empty());
        const bool footer = !s.rows.empty() || alert;
        list(x,y+57,w,bottom-y-(footer ? 101 : 71));
        if (footer) {
            d->AddLine({x,bottom-37},{x+w,bottom-37},line);
            const char *hint = failed ? tr("Не удалось сохранить. Проверьте доступ к файлу.","Save failed. Check file access.",
                "Не вдалося зберегти. Перевірте доступ до файлу.","保存失败，请检查文件权限。") :
                alert ? s.error.c_str() : insertLabel();
            symbol(Icon::Insert,x+9,bottom-19,alert?red:lilac);
            label(x+26,bottom-19,alert?red:soft,hint);
        }
    }
    confirmDelete();
    End();
    PopStyleColor(4);
    PopStyleVar(4);
    if (!menu) close();
    else if (back) {
        if (s.editing || s.bulk) backToList();
        else close();
    }
}
} // namespace book
