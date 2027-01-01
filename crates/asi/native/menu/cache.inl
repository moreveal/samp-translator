// Included inside diskCache. Keep the snapshot outside the per-frame stack.
CacheItem rows[24]{};
const char* entriesTitle(){
    return tr("Записи кэша","Cache entries","Записи кешу","缓存条目");
}
void includeGlyphs(UiGlyphs& glyphs){
    glyphs.includeText(page.search);
    for(unsigned i=0;i<page.count && i<24;++i){
        glyphs.includeText(rows[i].source);
        glyphs.includeText(rows[i].text);
    }
}
void sampleEntries(){
    static const char *sample[][2]={
        {"Entrega completada","Delivery completed"},
        {"Has recibido $500","You received $500"},
        {"Abrir inventario","Open inventory"},
        {"Puerta norte","North gate"},
        {"Vehículo cerrado","Vehicle locked"},
        {"¡Bienvenido de nuevo!","Welcome back!"}
    };
    page.count=0;
    for(const auto& pair:sample){
        if(*page.search && !strstr(pair[0],page.search) && !strstr(pair[1],page.search))continue;
        auto& row=rows[page.count++];
        row.id=page.count;
        row.flags=page.saved ? 0 : 1;
        snprintf(row.source,sizeof row.source,"%s",pair[0]);
        snprintf(row.text,sizeof row.text,"%s",pair[1]);
    }
}
void entries(float x,float y,float w,float h,bool demo,bool enabled,bool error){
    using namespace ImGui;
    using book::Icon;
    using book::Tone;
    auto& p=page;
    auto d=GetWindowDrawList();
    const double now=GetTime();
    auto refresh=[&](){
        p.refresh=p.reset=true;
        p.count=0;
        p.confirm=0;
        p.after=0;
    };
    if(!enabled && p.saved){p.saved=false;p.number=0;refresh();}
    const char* tabs[]={tr("Недавние","Recent","Нещодавні","最近"),tr("На диске","Saved","Збережені","已保存")};
    const float tabWidth=(w-8)*.5f;
    for(int i=0;i<2;++i){
        PushID(i);
        BeginDisabled((i && !enabled) || p.confirm);
        if(book::action("##tab",{x+i*(tabWidth+8),y+67},tabWidth,30,Icon::None,tabs[i],
                        int(p.saved)==i?Tone::Soft:Tone::Plain)){
            p.saved=i!=0;
            p.number=0;
            refresh();
        }
        EndDisabled();
        PopID();
    }
    const float top=y+107;
    d->AddRectFilled({x,top},{x+w,top+GetFrameHeight()},IM_COL32(36,30,53,255),8);
    book::symbol(Icon::Search,x+16,top+GetFrameHeight()*.5f,book::soft);
    SetCursorScreenPos({x+24,top});
    SetNextItemWidth(w-56);
    PushStyleColor(ImGuiCol_FrameBg,0u);
    BeginDisabled(p.confirm!=0);
    const bool changed=InputTextWithHint("##find",tr("Поиск по тексту и переводу","Search originals and translations",
        "Пошук за текстом і перекладом","搜索原文和译文"),p.search,sizeof p.search);
    PopStyleColor();
    const bool clear=*p.search && book::action("##clear",{x+w-30,top},28,GetFrameHeight(),Icon::Close,
        nullptr,Tone::Plain,tr("Очистить поиск","Clear search","Очистити пошук","清空搜索"));
    EndDisabled();
    if(changed || clear){
        if(clear)p.search[0]=0;
        p.number=0;
        refresh();
        p.after=now+.2;
    }
    unsigned state=1;
    if(demo){
        if(p.refresh)sampleEntries();
        p.refresh=false;
    }else if(p.refresh && now<p.after)state=2;
    else{
        state=cache_view(p.refresh?(p.saved?2:1):5,p.number,p.search,rows,0);
        if(state)p.refresh=false;
        if(state&1)p.count=state>>8;
        if(!state || state==2)p.count=0;
    }
    const float first=top+GetFrameHeight()+10, bottom=y+h-44;
    SetCursorScreenPos({x,first});
    PushStyleVar(ImGuiStyleVar_ItemSpacing,{0,0});
    PushStyleVar(ImGuiStyleVar_ScrollbarSize,6);
    if(p.reset){SetNextWindowScroll({0,0});p.reset=false;}
    BeginChild("##translations",{w,bottom-first},false,ImGuiWindowFlags_NoBackground);
    const float width=GetContentRegionAvail().x-6;
    const float rowHeight=(bottom-first)/std::max(1.f,std::floor((bottom-first)/(56.f)));
    if(!p.count){
        const char* status=!(state&1)?tr("Загрузка…","Loading…","Завантаження…","正在加载…"):
            *p.search?tr("Ничего не найдено","No matches","Нічого не знайдено","无结果"):
            tr("Нет записей","No entries","Немає записів","没有条目");
        book::emptyState(x,first,w,bottom-first,status,"",Icon::Search);
    }
    for(unsigned i=0;i<p.count && i<24;++i){
        auto& row=rows[i];
        const auto pos=GetCursorScreenPos();
        const float left=pos.x,right=left+width,mid=pos.y+rowHeight*.5f;
        PushID(int(row.id));
        const bool confirm=p.confirm==row.id;
        const bool recent=(row.flags&1)!=0;
        const bool hot=IsMouseHoveringRect(pos,{right,pos.y+rowHeight-1});
        auto draw=GetWindowDrawList();
        if(hot || confirm)draw->AddRectFilled(pos,{right,pos.y+rowHeight-1},
            book::tint(confirm?book::red:book::lilac,20),7);
        if(i)draw->AddLine(pos,{right,pos.y},book::line);
        const float stop=right-(confirm?162.f:recent?78.f:41.f);
        draw->PushClipRect({left,pos.y},{stop,pos.y+rowHeight-1},true);
        book::label(left+8,mid-9,*row.source ? book::soft : book::quiet,*row.source ? row.source :
            tr("Оригинал не сохранён","Original unavailable","Оригінал не збережено","未保存原文"));
        book::label(left+8,mid+9,book::white,row.text);
        draw->PopClipRect();
        if(hot && GetIO().MousePos.x<stop && (book::textWidth(row.text)>stop-left-8 ||
            book::textWidth(row.source)>stop-left-8 || (row.flags&2))){
            BeginTooltip();
            PushTextWrapPos(340);
            if(row.flags&2) TextUnformatted(tr("Пример для модели","Model example","Приклад для моделі","模型示例"));
            if(*row.source)TextUnformatted(row.source);
            TextUnformatted(row.text);
            PopTextWrapPos();
            EndTooltip();
        }
        const char* remove=tr("Удалить","Delete","Видалити","删除");
        if(confirm){
            if(book::action("##confirm",{right-155,mid-15},81,30,Icon::None,remove,Tone::Danger)){
                if(!demo && cache_view(4,0,nullptr,nullptr,row.id))p.notice=0;
                p.confirm=0;
            }
            if(book::action("##cancel",{right-70,mid-15},70,30,Icon::None,
                tr("Отмена","Cancel","Скасувати","取消"),Tone::Soft))p.confirm=0;
        }else{
            BeginDisabled(p.confirm!=0);
            if(recent && book::action("##retry",{right-73,mid-16},32,32,Icon::Restore,nullptr,Tone::Plain,
                tr("Перевести заново","Translate again","Перекласти знову","重新翻译"))){
                if(!demo && cache_view(3,0,nullptr,nullptr,row.id))p.notice=now+3;
            }
            if(book::action("##delete",{right-35,mid-16},32,32,Icon::Trash,nullptr,Tone::Delete,remove))
                p.confirm=row.id;
            EndDisabled();
        }
        SetCursorScreenPos(pos);
        Dummy({width,rowHeight});
        PopID();
    }
    EndChild();
    PopStyleVar(2);
    d->AddLine({x,bottom+1},{x+w,bottom+1},book::line);
    const unsigned flags=demo?1:cache_view(0,0,nullptr,nullptr,0);
    const char *note=error?tr("Ошибка диска. Проверьте доступ.","Disk error. Check access.","Помилка диска. Перевірте доступ.","磁盘错误。请检查权限。"):
        p.confirm?tr("Удалить эту запись из кэша?","Delete this cache entry?","Видалити цей запис кешу?","删除此缓存条目？"):
        flags&4?tr("Проверьте язык и подключение","Check language and connection","Перевірте мову та з’єднання","请检查语言和连接"):
        p.notice>now?tr("Повтор запрошен","Retry requested","Повтор запитано","已请求重试"):
        p.saved?tr("Оригинал и перевод","Original and translation","Оригінал і переклад","原文和译文"):
        tr("Перевести заново","Translate again","Перекласти знову","重新翻译");
    const bool retry=!p.saved && !error && !p.confirm && !(flags&4) && p.notice<=now;
    if(retry)book::symbol(Icon::Restore,x+9,bottom+23,book::lilac);
    book::label(x+(retry?24:0),bottom+23,p.confirm || error ? book::red : book::soft,note);
    if(p.number || p.count>24){
        BeginDisabled(!p.number || p.confirm);
        if(book::action("##prev",{x+w-86,bottom+7},30,30,Icon::Back)){--p.number;refresh();}
        EndDisabled();
        char n[16];snprintf(n,sizeof n,"%u",p.number+1);
        book::label(x+w-45,bottom+23,book::white,n);
        BeginDisabled(p.count<=24 || p.confirm);
        if(book::action("##next",{x+w-30,bottom+7},30,30,Icon::Right)){++p.number;refresh();}
        EndDisabled();
    }
}
