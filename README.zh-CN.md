<div align="center">

[English](README.md) · [Русский](README.ru.md) · **简体中文**

# <img src="site/assets/logo.svg" width="44" alt=""> SAMP Translator 2.5

用中文看懂外服聊天和对话框，直接打中文，发送前就能预览译文。

**无需密钥即可在本机翻译，也可接入能参考聊天记录的模型。**

<a href="https://github.com/moreveal/samp-translator/releases/download/v2.5.1/SAMPTranslator.zip"><img src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD%202.5-7448D8?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="下载 2.5"></a>&nbsp; <a href="https://moreveal.github.io/samp-translator/en.html#demo"><img src="https://img.shields.io/badge/%E5%9C%A8%E7%BA%BF%E4%BD%93%E9%AA%8C-34314B?style=for-the-badge" alt="在线体验"></a>&nbsp; <a href="https://godonate.ru/s/moreveal"><img src="https://img.shields.io/badge/%E6%94%AF%E6%8C%81%E9%A1%B9%E7%9B%AE-A63869?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white" alt="支持项目"></a>

[快速开始](#快速开始) · [上下文怎样影响翻译](#上下文怎样影响翻译) · [翻译模式](#翻译模式) · [接入 API](#在线服务与-api) · [操作方式](#操作方式) · [兼容性](#兼容性)

<img src="docs/chat.webp" alt="SA-MP 游戏内聊天翻译、输入框下方的回复预览和鼠标悬停查看原文" width="960">

<kbd>Ctrl + Alt + T</kbd> 设置 &nbsp; · &nbsp; <kbd>Enter</kbd> 发送译文 &nbsp; · &nbsp; <kbd>右 Shift + Enter</kbd> 发送原文

</div>

## 快速开始

1. 关闭 GTA San Andreas，[下载 SAMPTranslator.zip](https://github.com/moreveal/samp-translator/releases/download/v2.5.1/SAMPTranslator.zip)，移除旧版翻译插件。
2. 将 `SAMPTranslator.asi` 放到 `gta_sa.exe` 所在目录。Windows 上需要 ASI 加载器，压缩包不含游戏和加载器。
3. 启动 SA-MP，按 **Ctrl + Alt + T**，在菜单顶部选择 **ZH**。设置**服务器语言**和**你的语言**，然后打开顶部的总开关。插件会自动检测并记住每个服务器的编码。

**支持 Unicode 的开发版**会在后台自动下载一次 [SAMP Unicode 字体包](https://github.com/moreveal/samp-unicode/releases/tag/fonts-v1)。共享文件保存在 `%LOCALAPPDATA%\SAMPUnicode\fonts\`，占用 54.09 MiB。下载期间聊天功能照常运行，无需额外的 ASI 或手动安装字体。

**离线翻译由 Firefox Translations 提供。** 首次使用时，插件会联网下载所需的语言包。俄语 → 英语的语言包约占 31 MiB，回复可能还需要反向语言包。中文离线翻译使用简体中文，两个非英语语言之间的翻译会以英语为中转。

游戏仍然需要连接服务器。选择 **使用 CPU** 后，插件在你的电脑上翻译文本，无需将文本发送给翻译服务，也无需 API 密钥、独立显卡、Python、MoonLoader 或 SAMPFUNCS。

[完整安装说明](INSTALL.zh-CN.md) · [在浏览器中体验 Firefox 翻译](https://moreveal.github.io/samp-translator/en.html#demo)（演示支持英、俄、西、德、法五种语言，不含插件的游戏语境模型和聊天上下文）

## 上下文怎样影响翻译

**「我卡了」是网络延迟，还是车卡住了？** 翻译收到的消息或你发出的回复时，插件可以把最近最多六行聊天原文交给支持 Chat Completions 的模型，帮助它判断你说的是哪一种情况。

| 上一句 | 你的回复 | 符合语境的英文 |
| --- | --- | --- |
| 你怎么瞬移了？网络延迟很高吗？ | 我卡了 | I'm lagging. |
| 车卡在墙里了？你能出来吗？ | 我卡了 | I'm stuck. |

可以用这两段对话测试自己的模型。[单独翻译这句话](bench/chat_context.py)时，Firefox 给出的是「I'm stuck.」。加上聊天记录后，实际结果取决于所选模型。

**英语和俄语互译时，内置翻译器无需聊天记录也能识别部分游戏术语。** 插件内置的小模型会对照原文和最终译文。下面是两条[离线测试结果](docs/CONTEXT.md#game-terms-in-the-readme)，括号里是中文释义。

| 原文 | Firefox Translations | 结合游戏语境后 |
| --- | --- | --- |
| i was driving to spawn | Я ехал на нерест（去产卵） | Я ехал на спавн（开车去出生点） |
| how much is a truck skin? | Сколько стоит кожа грузовика?（卡车的皮革） | Сколько стоит скин грузовика?（卡车皮肤） |

## 翻译模式

**每项功能都可以单独选择翻译引擎。** 例如，本机翻译收到的聊天消息，角色扮演时用语言模型翻译自己发出的消息，对话框回复则保留原文。点击各开关旁的齿轮即可选择连接并设置本地备用翻译。

| 你想做什么 | 选择 | 翻译方式 |
| --- | --- | --- |
| 不填密钥，也不按条付费 | **使用 CPU** | Firefox 逐条翻译，遇到俚语和简短回复时可能会误解。 |
| 参考前几句对话 | **OpenAI** 或 **OpenAI Compatible** | 使用云端模型，或通过 **Ollama**、**LM Studio** 在本机运行模型。模型可以参考聊天记录和对话框标题。 |
| 使用熟悉的翻译服务 | <img src="docs/providers/deepl-color.svg" width="18" height="18" alt="">&nbsp;**DeepL Free / Pro**、<img src="docs/providers/google-color.svg" width="18" height="18" alt="">&nbsp;**Google Translate**、<picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/yandex-dark.png"><img src="docs/providers/yandex-light.png" width="18" height="18" alt=""></picture>&nbsp;**Yandex Cloud**、**YandexFree** 或 **LibreTranslate** | 不会额外发送聊天记录。能连上 YandexFree 时，无需密钥即可使用。 |

<details>
<summary><strong>为什么默认选用 31 MiB 的模型？</strong></summary>

在 [60 条俄语 → 英语游戏消息的对比测试](bench/GPU.md)中，Firefox 有 **46 条**准确传达了原意，超过了 OPUS、M2M100 和 NLLB。这三个模型的大小在 150 到 601 MiB 之间。MADLAD-400 3B 有 **51 条**通过，模型大小为 2,823 MiB。

这是开发阶段的一次测试，由一人评判，只涵盖俄语到英语，不含在线服务。[CPU 测试结果](bench/RESULTS.md) · [游戏语境模型评测](docs/CONTEXT.md#offline-evaluation)

</details>

## 在线服务与 API

| 连接 | 示例 |
| --- | --- |
| 云端模型 | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/openai-dark.png"><img src="docs/providers/openai-light.png" width="18" height="18" alt=""></picture>&nbsp;OpenAI &nbsp; <img src="docs/providers/deepseek-color.svg" width="18" height="18" alt="">&nbsp;DeepSeek &nbsp; <img src="docs/providers/gemini-color.svg" width="18" height="18" alt="">&nbsp;Gemini &nbsp; <img src="docs/providers/openrouter-color.svg" width="18" height="18" alt="">&nbsp;OpenRouter &nbsp; <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/groq-dark.png"><img src="docs/providers/groq-light.png" width="18" height="18" alt=""></picture>&nbsp;Groq &nbsp; <img src="docs/providers/qwen-color.svg" width="18" height="18" alt="">&nbsp;Qwen |
| 本机模型 | <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/ollama-dark.png"><img src="docs/providers/ollama-light.png" width="18" height="18" alt=""></picture>&nbsp;Ollama &nbsp; <picture><source media="(prefers-color-scheme: dark)" srcset="docs/providers/lmstudio-dark.png"><img src="docs/providers/lmstudio-light.png" width="18" height="18" alt=""></picture>&nbsp;LM&nbsp;Studio |

OpenAI 可直接选择 **OpenAI** 预设。其他模型请选择 **OpenAI Compatible**，填写支持 **Chat Completions** 的基础 URL，然后点击 **测试翻译**。

### 接入自己的 API

1. 按 **Ctrl + Alt + T**，打开 **连接 → + 添加服务**。如果只打算使用在线翻译，请先配置服务，再启用翻译。
2. 选择预设服务或 **OpenAI Compatible**。自建服务填写基础 URL，例如 `https://api.example.com/v1`。插件会自动补上 `/chat/completions`。
3. 按服务要求填写密钥，从列表选择模型或手动输入模型 ID。点击 **测试翻译**，确认可用后点击 **添加连接**。
4. 返回主菜单，点击需要翻译的项目旁边的齿轮，选择已保存的连接。设置立即生效。

<p align="center"><img src="docs/connections.png" width="600" alt="已保存的连接及复制和删除按钮"></p>

<details>
<summary><strong>连接界面、本地服务器地址与模型检查</strong></summary>

<p align="center"><img src="docs/connection.png" width="600" alt="翻译菜单中的 OpenAI Compatible 连接设置"></p>

| 服务器 | 基础 URL |
| --- | --- |
| OpenAI | `https://api.openai.com/v1` |
| 本机上的 Ollama | `http://127.0.0.1:11434/v1` |
| 本机上的 LM Studio | `http://127.0.0.1:1234/v1` |

远程服务器必须使用 HTTPS。刷新图标只检查服务器是否响应，要确认密钥和所选模型是否可用，请运行测试翻译。要在同一服务器上试另一个模型，点击连接旁的双方框图标，换一个模型，再点击 **添加连接**。原连接的设置保持不变。

[响应格式、限制与故障排查（英文）](docs/ONLINE.md)

</details>

> [!IMPORTANT]
> **输入时草稿留在本机。** 只有装好本地模型才能预览。使用在线服务时，按 **Enter** 会请求最终译文并发送消息，点击 **↑** 则会将最终译文放回输入框供你修改。最终译文可能和预览不同。
>
> 即使收到的消息由本机翻译或未开启翻译，用于回复的模型仍可能收到最近的聊天记录。上下文、测试和重试都可能产生费用。[发送给服务的内容](docs/ONLINE.md#compatible-models)

<details>
<summary><strong>聊天记录、对话框翻译和本地备用翻译如何工作</strong></summary>

插件可以通过一次请求将整个对话框发送给 Chat Completions 服务，包括标题、按钮和需要滚动才能看到的列表行。各部分翻译完成后就会显示。新消息优先处理，在聊天记录还没翻译完时可能会单独发起请求。

使用语言模型时，插件会根据聊天频率等待 50 到 300 毫秒，将收到的消息合并翻译。批次满后立即发送，按 Enter 发送回复也无需等待。插件会自动请求最多 16,384 个输出令牌。如果翻译后的命令超过客户端 128 字节的输入缓冲区，插件可能会额外请求一次更短的译文，产生额外费用。

翻译收到的聊天消息、发出的聊天消息和对话框回复时，Chat Completions 模型最多可以收到最近六条聊天原文，包括已有的独立前缀。当前翻译的消息不会在上文中重复出现。即使接收的消息由本机或其他服务翻译，或根本不翻译，发送时使用的模型仍可能收到这些记录。翻译对话框时，模型还可能收到窗口标题和列名。额外的上下文可能增加输入费用。

如果 Chat Completions 服务支持流式传输，每行译文完成后即可显示，无需等待其他行或词典更新。插件会保留已完成的译文，只重试缺失或无效的片段。遇到请求限流时，排队中的消息会等到暂停结束后继续处理。重试也可能计入 API 用量。

在线服务不可用时，本地备用会尝试使用已安装的模型。如果仍然无法翻译，收到的文字会保留原文，待发送的草稿不会发出。

</details>

## 操作方式

| 操作 | 方法 |
| --- | --- |
| 打开或关闭设置 | 按 **Ctrl + Alt + T** 打开菜单，松开 **Esc** 关闭 |
| 查看原文 | 将鼠标移到聊天行上，眼睛图标用于切换此功能 |
| 发送译文 | 按 **Enter**，如果还在翻译，插件会等待最终结果 |
| 修改译文 | 点击草稿旁的 **↑**，修改输入框中的文字后按 **Enter** |
| 按原样发送输入内容 | 按 **右 Shift + Enter** |

聊天、对话框、玩家头顶的聊天气泡和 3D 标签会直接在原位置显示译文。翻译过程中保留原文。对话框回复翻译可以单独启用，密码字段不参与翻译。预览显示在按钮下方，空间不足时移到对话框上方。

开启发送聊天翻译后，草稿会显示**整条命令**：包含斜杠的第一个词保持原样，后面的内容按正常流程翻译。发送前请检查预览，尤其是服务器要求特定参数时。可以点击 **↑** 修改整行，或用 **右 Shift + Enter** 发送原文。在聊天中输入敏感信息前，请先关闭发送文字翻译。

<details>
<summary><strong>聊天设置、物体文字和自己发出的消息</strong></summary>

如果菜单顶部的总开关已关闭，说明所有翻译功能都处于暂停状态，各项开关会保留自己的设置。点击功能名称或开关即可切换，将鼠标移到变暗的功能上，可以查看不可用的原因。

在兼容的聊天插件中，**屏幕文字** 开关也控制聊天设置、列表选项和任务提示的翻译。如果聊天插件限制了字符范围，翻译器会从所选字体中加载额外字符。只有内置字体可使用已安装的 Windows 字体补充缺失的字符。这些功能仍需在游戏内验证。

开启 **物体文字** 可翻译服务器绘制在招牌、告示牌等物体上的文字。这是实验功能，默认关闭，不会识别图片中的文字。如果译文放不下，或字体、Windows 代码页无法显示，插件会保留原文。

发送消息后的四秒内，如果聊天、聊天气泡或其他收到的文字中出现了刚发出的内容，插件会在对应位置恢复你原先输入的措辞，即使服务器省略了 `/ask` 之类的命令或数字 ID，也可以匹配。周围的文字仍会翻译。修改过的译文或拆分发送的消息会保留实际发出的部分。其他玩家在这四秒内发送的相同文字也可能匹配。

</details>

[玩家指南（英文）](docs/USAGE.md) · [翻译模型（英文）](docs/MODELS.md)

**翻译缓存** · 默认开启接收文字的磁盘缓存。按 **Ctrl + Alt + T**，在**接收时翻译**下打开**翻译缓存**，即可查看保存的译文数量、本次连接的命中次数和磁盘占用。可以单独关闭当前服务器的磁盘缓存，已保存的记录会保留，内存中的译文仍可复用。要删除记录，请在**清除缓存**下选择**此服务器**或**所有服务器**并确认。

<details>
<summary>译文何时保存，磁盘上有哪些数据</summary>

插件可以立即复用内存中的译文。同一段文字出现三次且每次间隔至少 10 秒，或重启游戏后再次出现时，插件会将译文保存到磁盘。重复绘制同一行不计次数。如果每次启动游戏只出现一次，第三次启动时就可以复用磁盘上的译文。复用语言模型的译文还要求上下文一致，例如最近的聊天记录或对话框标题。

`%LOCALAPPDATA%/SAMPTranslator/v1/servers/<ip_port>/cache` 中的文件经过压缩和加密。插件不会单独保存原文日志，但译文本身可能包含个人信息。

</details>

**命令词典** · 将鼠标悬停在「词典」上可查看当前服务器已保存的命令数。可按命令、分类或描述搜索。点击一行会打开聊天框并将命令填入空白输入框。补充参数后按 Enter 发送。点击铅笔可编辑条目，点击垃圾桶会先确认删除。点击「添加」创建条目，选择或输入分类，点击图标可更换分类图标。点击分类标题旁的铅笔可为整个分类更改名称和图标，包括搜索结果以外的命令。

**自动收集** 默认对每个服务器关闭。它会从聊天、对话框、玩家头顶的气泡、3D 标签、屏幕文字、浏览器界面和物体上的文字中查找新命令。语言模型可以在翻译请求中同时说明命令。使用本机翻译或关闭翻译时，也可为词典单独选择模型。服务可能收到整批文本，包括标题、相邻的行以及该服务器的分类名称。不会收集草稿和密码输入框的内容。模型会收到指示，优先使用已有的匹配分类。新分类的首字母会大写，手动重命名时保留你的写法。不支持流式传输的服务可能会收到单独的词典请求。服务可能收费。已保存的条目优先。聊天中保留命令原文，词典中则分别列出简写的各个形式。例如，`/(open)(close)door` 会分为 `/opendoor` 和 `/closedoor`。模型会根据上下文判断是否收录命令，包括括号或引号内的命令。对于服务器拒绝或含义不明的命令，模型可以跳过部分或全部候选项。后续的帮助信息可以提供新的上下文。

点击词典中的齿轮图标，可折叠或展开分类、重新允许收集已删除的命令，或清空当前服务器的词典。确认清空后会删除所有条目和排除项，保留收集设置。

## 兼容性

目标客户端为 Windows 上的 **SA-MP 0.3.7 R1、R2、R3-1、R4、R5-1 和 0.3.DL-1**。六个版本均有[客户端库测试](docs/BUILD.md)，**完整的游戏内验证仍未完成**。实际可翻译的范围取决于客户端、服务器和启动器。

中文菜单不代表所有服务器都能收发或显示中文。UTF-8 可以承载中文，旧编码可能无法发送中文译文。原生聊天和对话框的字形覆盖也由游戏控制，无法安全显示的内容会保留原文。

CEF 翻译属于实验功能。进程内适配器已在 CEF 140、150 和 154 的测试环境中检查。独立浏览器进程需要兼容的适配器。[CEF 兼容性说明](docs/cef.md)

[验证状态（英文）](docs/VALIDATION.md) · [反馈问题](https://github.com/moreveal/samp-translator/issues)

<sub>[构建与测试（英文）](docs/BUILD.md) · [第三方声明](THIRD-PARTY.txt)</sub>
