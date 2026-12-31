extern "C" unsigned dictionary_read(unsigned, unsigned *, const char *,
    void (*)(const char *,const char *,const char *));
extern "C" bool dictionary_change(unsigned, unsigned, const char *, const char *, const char *, unsigned, unsigned);

namespace book {
struct Row { std::string name, category, description; };
struct Page {
    unsigned profile = 0, revision = 0, provider = 0;
    bool open = false, editing = false, existing = false, more = false, removing = false, invalid = false;
    int from = 0, to = 0;
    char search[128]{}, name[65]{}, category[97]{}, description[257]{};
    Row preview;
    std::vector<Row> rows;
};
Page state;
void receive(const char *name, const char *category, const char *description) {
    if (!name) state.rows.clear();
    else if (!*name) state.preview = {name,category,description};
    else state.rows.push_back({name,category,description});
}
bool change(unsigned action, unsigned mode = 0, unsigned engine = 0) {
    auto &s = state;
    s.invalid = !dictionary_change(s.profile, action, s.name, s.category, s.description, mode, engine);
    return !s.invalid;
}
void close() {
    if (state.open) change(4);
    state = {};
}
void edit(const Row &r) {
    auto &s = state;
    s.editing = true;
    s.existing = !r.name.empty();
    if (!s.existing) s.revision = 0;
    s.removing = s.more = s.invalid = false;
    s.from = src;
    s.to = dst;
    strcpy_s(s.name,r.name.c_str());
    strcpy_s(s.category,r.category.c_str());
    strcpy_s(s.description,r.description.c_str());
    change(4);
}
void enginePicker(unsigned current, bool llmOnly) {
    using namespace ImGui;
    const char *empty = tr("Выберите LLM", "Choose an LLM", "Виберіть LLM", "选择语言模型");
    if (llmOnly && !std::any_of(entries,entries+entryCount,[](const HubEntry &e){return languageModel(e.kind);})) {
        TextWrapped("%s",tr("Добавьте LLM в «Подключениях»","Add an LLM in Connections",
            "Додайте LLM у підключеннях","请先在连接中添加语言模型"));
        return;
    }
    if (current && !std::any_of(entries,entries+entryCount,[&](const HubEntry &e){
        return e.slot == current && (!llmOnly || languageModel(e.kind));
    })) {
        current = 0;
        if (!llmOnly) state.provider = 0;
    }
    SetNextItemWidth(-1);
    const char *label = llmOnly && !current ? empty : connectionName(current);
    if (BeginCombo("##engine",label)) {
        for (size_t i = llmOnly ? 1 : 0; i <= entryCount; ++i) {
            unsigned slot = i ? entries[i-1].slot : 0;
            if (llmOnly && (entries[i-1].kind < 2 || entries[i-1].kind > 10)) continue;
            PushID(int(slot));
            if (Selectable(connectionName(slot),slot == current)) {
                if (llmOnly) change(5,0,slot);
                else state.provider = slot;
            }
            PopID();
        }
        EndCombo();
    }
}
void draw() {
    using namespace ImGui;
    auto &s = state;
    entryCount = online_entries(entries,49);
    s.preview = {};
    auto old = s.revision;
    unsigned flags = dictionary_read(s.profile,&s.revision,s.editing && !s.existing ? "" : s.search,receive);
    if (old != s.revision)
        std::sort(s.rows.begin(),s.rows.end(),[](const Row &a,const Row &b){
            return a.category == b.category ? a.name < b.name : a.category < b.category;
        });
    const auto size = GetIO().DisplaySize;
    SetNextWindowPos({size.x*.5f,size.y*.5f},ImGuiCond_Always,{.5f,.5f});
    SetNextWindowSize({std::min(490.f,size.x-12),std::min(508.f,size.y-12)});
    PushStyleVar(ImGuiStyleVar_WindowPadding,{16,12});
    Begin("###command-book",nullptr,ImGuiWindowFlags_NoDecoration | ImGuiWindowFlags_NoSavedSettings);
    PopStyleVar();
    const float w = GetContentRegionAvail().x;
    if (Button(tr("Назад","Back","Назад","返回"))) {
        if (s.editing) { change(4); s.editing = false; s.revision = 0; }
        else close();
        End(); return;
    }
    SameLine();
    TextColored(accent,"%s",tr("Словарь команд","Command dictionary","Словник команд","命令词典"));
    if (!(flags & 1)) {
        TextWrapped("%s",flags & 4 ? tr("Ошибка чтения commands.json","Cannot read commands.json","Помилка читання commands.json","无法读取 commands.json")
            : tr("Подключитесь к серверу","Connect to a server","Підключіться до сервера","请连接服务器"));
        End(); return;
    }
    if (s.invalid || (flags & 4))
        TextColored(ImVec4(1,.55f,.52f,1),"%s",tr("Проверьте поля и подключение","Check the fields and connection","Перевірте поля та з’єднання","请检查字段和连接"));
    if (!s.editing) {
        bool enabled = flags & 2;
        if (Checkbox(tr("Пополнять из чата","Learn from chat","Додавати з чату","从聊天中收集"),&enabled)) change(0);
        SameLine();
        TextDisabled("LLM");
        if (IsItemHovered()) SetTooltip("%s",tr("Строки с новыми командами отправляются в LLM даже без перевода чата. Возможна плата.",
            "New command lines go to an LLM even with chat translation off. Charges may apply.",
            "Рядки з новими командами надсилаються до LLM навіть без перекладу чату. Можлива оплата.",
            "即使关闭聊天翻译，含新命令的行也会发送给语言模型，可能收费。"));
        if (enabled) {
            TextDisabled("%s",tr("LLM, если чат переводится без неё","LLM when chat has no language model","LLM, коли чат без мовної моделі","聊天未用语言模型时"));
            enginePicker(flags >> 8,true);
        }
        SetNextItemWidth(w-46);
        if (InputTextWithHint("##find",tr("Команда, категория или описание","Command, category or description","Команда, категорія чи опис","搜索命令、分类或描述"),s.search,sizeof s.search))
            s.revision = 0;
        SameLine();
        if (Button("+",{36,0})) edit({});
        BeginChild("##commands",{0,0});
        std::string category;
        for (const auto &row : s.rows) {
            if (category != row.category) {
                category = row.category;
                Spacing();
                TextColored(accent,"%s",category.c_str());
                Separator();
            }
            PushID(row.name.c_str());
            const float width = GetContentRegionAvail().x;
            const auto label = row.name + "  —  " + row.description;
            const auto p = GetCursorScreenPos();
            const auto height = CalcTextSize(label.c_str(),nullptr,false,width-12).y+10;
            if (Selectable("##command",false,0,{width,height})) edit(row);
            GetWindowDrawList()->AddText(GetFont(),GetFontSize(),{p.x+6,p.y+5},GetColorU32(ImGuiCol_Text),label.c_str(),nullptr,width-12);
            PopID();
        }
        if (s.rows.empty()) TextDisabled("%s",*s.search ? tr("Ничего не найдено","No matches","Нічого не знайдено","无结果") :
            tr("Добавьте команду кнопкой +","Use + to add a command","Додайте команду кнопкою +","点 + 添加命令"));
        EndChild();
    } else {
        bool changed = false;
        SetNextItemWidth(-1);
        changed |= InputTextWithHint("##command","/command",s.name,sizeof s.name,
            s.existing ? ImGuiInputTextFlags_ReadOnly : ImGuiInputTextFlags_CharsNoBlank);
        SetNextItemWidth(-1);
        changed |= InputTextWithHint("##category",tr("Категория","Category","Категорія","分类"),s.category,sizeof s.category);
        SetNextItemWidth(-1);
        changed |= InputTextWithHint("##description",tr("Описание","Description","Опис","描述"),s.description,sizeof s.description);
        if (changed) {
            s.removing = false;
            if ((flags & 8) || s.invalid || (flags & 4) || !s.preview.description.empty()) change(4);
            s.preview = {};
            changed = false;
        }
        const bool duplicate = !s.existing && std::any_of(s.rows.begin(),s.rows.end(),[&](const Row &r){return r.name == s.name;});
        if (duplicate) TextDisabled("%s",tr("Уже есть в словаре","Already in dictionary","Уже є у словнику","词典中已存在"));
        BeginDisabled(duplicate || !*s.name || !*s.category || !*s.description);
        if (Button(tr("Сохранить","Save","Зберегти","保存")) && change(1)) {
            change(4); s.editing=false; s.revision=0;
            if (!s.existing) s.search[0]=0;
        }
        EndDisabled();
        SameLine();
        if (Button(tr("Ещё","More","Ще","更多"))) { s.more=!s.more; s.removing=false; }
        if (s.existing) {
            SameLine();
            if (Button(s.removing ? tr("Подтвердить","Confirm","Підтвердити","确认") : tr("Удалить","Delete","Видалити","删除"))) {
                if (s.removing && change(2)) { change(4); s.editing=false; }
                s.removing=true;
            }
        }
        if (s.more) {
            Separator();
            int next = s.from;
            if (pick("##from",next,languages[textLocale],languageCount,(w-10)/2)) {
                selectLanguage(s.from,s.to,next);
                changed = true;
            }
            SameLine();
            next = s.to;
            if (pick("##to",next,languages[textLocale],languageCount,(w-10)/2)) {
                selectLanguage(s.to,s.from,next);
                changed = true;
            }
            const auto previousProvider = s.provider;
            enginePicker(s.provider,false);
            if (changed || previousProvider != s.provider) {
                change(4);
                s.preview = {};
            }
            unsigned pair=0;
            for (unsigned i=1;i<IM_ARRAYSIZE(routes);++i)
                if (routes[i].src==s.from && routes[i].dst==s.to) pair=i;
            BeginDisabled(!pair || (flags & 8) || !*s.category || !*s.description);
            if (Button(flags & 8 ? "..." : tr("Перевести","Translate","Перекласти","翻译"))) change(3,pair,s.provider);
            EndDisabled();
            if (!s.preview.description.empty()) {
                TextWrapped("%s · %s",s.preview.category.c_str(),s.preview.description.c_str());
                if (Button(tr("Применить","Apply","Застосувати","应用"))) {
                    strcpy_s(s.category,s.preview.category.c_str());
                    strcpy_s(s.description,s.preview.description.c_str());
                    change(4);
                }
            }
        }
    }
    End();
}
} // namespace book
