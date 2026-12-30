<div align="center">

[English](README.md) · [Русский](README.ru.md) · **简体中文**

# SAMP Translator 2.4

**用自己的语言看聊天，回复译文就在输入框下方，发出前先看一眼。**

选择现成的翻译服务，接入自己的 OpenAI 兼容 API，<br>
也可以使用 CPU 离线翻译。

<a href="https://github.com/moreveal/samp-translator/releases/download/v2.4.0/SAMPTranslator.zip"><img src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD%202.4-7448D8?style=for-the-badge&amp;logo=github&amp;logoColor=white" alt="下载 2.4"></a>&nbsp; <a href="#快速开始"><img src="https://img.shields.io/badge/%E5%BF%AB%E9%80%9F%E5%BC%80%E5%A7%8B-34314B?style=for-the-badge&amp;logo=readthedocs&amp;logoColor=white" alt="快速开始"></a>&nbsp; <a href="https://godonate.ru/s/moreveal"><img src="https://img.shields.io/badge/%E6%94%AF%E6%8C%81%E9%A1%B9%E7%9B%AE-A63869?style=for-the-badge&amp;logo=githubsponsors&amp;logoColor=white" alt="支持项目"></a>

[在线服务与 API](#在线服务与-api) · [翻译模式](#翻译模式) · [操作方式](#操作方式) · [兼容性](#兼容性)

<img src="docs/chat.webp" alt="游戏内聊天翻译，以及鼠标悬停时显示的原文" width="960">

</div>

## 在线服务与 API

**聊天和角色扮演推荐使用能参考聊天记录的大语言模型（LLM）。** 如果已有 OpenAI API 密钥，选择 **OpenAI**，粘贴密钥并选择模型即可。其他兼容接口可选 **OpenAI Compatible**。也可以通过 **Ollama** 或 **LM Studio** 在自己的电脑上运行模型。

**Firefox Translations** 是内置的 CPU 机器翻译引擎。下载语言包后即可离线使用，无需密钥，也没有按次费用。它逐条翻译消息，不参考聊天记录。

<div align="center">
<table>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/openai.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/openai.png" width="34" height="34" alt=""></picture><br><strong>OpenAI</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/deepseek-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/deepseek-color.png" width="34" height="34" alt=""></picture><br><strong>DeepSeek</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/gemini-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/gemini-color.png" width="34" height="34" alt=""></picture><br><strong>Gemini</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/openrouter-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/openrouter-color.png" width="34" height="34" alt=""></picture><br><strong>OpenRouter</strong></td>
  </tr>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/groq.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/groq.png" width="34" height="34" alt=""></picture><br><strong>Groq</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/qwen-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/qwen-color.png" width="34" height="34" alt=""></picture><br><strong>Qwen</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/ollama.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/ollama.png" width="34" height="34" alt=""></picture><br><strong>Ollama</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/lmstudio.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/lmstudio.png" width="34" height="34" alt=""></picture><br><strong>LM Studio</strong></td>
  </tr>
  <tr>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/deepl-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/deepl-color.png" width="34" height="34" alt=""></picture><br><strong>DeepL</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/google-color.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/google-color.png" width="34" height="34" alt=""></picture><br><strong>Google Translate</strong></td>
    <td align="center" width="25%"><picture><source media="(prefers-color-scheme: dark)" srcset="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/dark/yandex.png"><img src="https://cdn.jsdelivr.net/npm/@lobehub/icons-static-png@2.13.0/light/yandex.png" width="34" height="34" alt=""></picture><br><strong>Yandex</strong></td>
    <td align="center" width="25%"><img src="https://raw.githubusercontent.com/LibreTranslate/LibreTranslate/main/libretranslate/static/icon.svg" width="34" height="34" alt=""><br><strong>LibreTranslate</strong></td>
  </tr>
</table>
</div>

**想先试试，不想填密钥？** 可以选择 **YandexFree**，无需 API 密钥或模型 ID。能否连接取决于你的网络。插件也能直接连接 **Yandex Cloud**、**DeepL Free / Pro**、**Google Translate**，以及自建的 **LibreTranslate** 服务。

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

远程服务器必须使用 HTTPS。刷新图标只检查服务器是否响应；要确认密钥和所选模型是否可用，请运行测试翻译。要在同一服务器上试另一个模型，点击连接旁的双方框图标，换一个模型，再点击 **添加连接**。原连接的设置保持不变。

[响应格式、限制与故障排查（英文）](docs/ONLINE.md)

</details>

> [!IMPORTANT]
> 输入过程中，草稿仅在本机处理，由已安装的本地模型提供预览。使用在线翻译时，按 **Enter** 才会请求最终译文并发送消息，点击 **↑** 则会请求译文用于编辑。最终措辞可能与预览不同。服务商可能对翻译和连接测试收费。

## 翻译模式

**看聊天和发回复，可以用不同的翻译方式。** 例如，收到的聊天用 CPU 翻译，自己的聊天回复用在线模型，同时关闭对话框回复翻译。每个翻译开关旁的齿轮都可以单独选择翻译方式，并设置本地备用。

| 模式 | 适合什么情况 | 需要准备什么 |
| --- | --- | --- |
| **LLM · Chat Completions** | 需要根据上文理解俚语和对话 | API 密钥或自己的模型服务器 |
| **机器翻译服务** | 已经在用 DeepL 等服务 | 连接到服务即可。不会发送聊天记录 |
| **CPU · Firefox Translations** | 希望离线翻译，不需要聊天记录 | 俄语 → 英语语言包约占 31 MiB，翻译回复可能还需要反向语言包 |

### 上下文怎样影响翻译

在 [CPU 测试](bench/chat_context.py)中，Firefox 把“我卡了”译成了 **I'm stuck.**（我被卡住了）。可以用下面两组对话测试自己的模型。最后一列是符合语境的参考译文，实际结果取决于模型。

| 上一句 | 你的回复 | 参考译文 |
| --- | --- | --- |
| 你怎么瞬移了？网络延迟很高吗？ | 我卡了 | I'm lagging. |
| 车卡在墙里了？你能出来吗？ | 我卡了 | I'm stuck. |

<details>
<summary><strong>为什么由玩家自己选择 GPU 模型</strong></summary>

我们用[同样的 60 条俄语游戏消息测试英译效果](bench/GPU.md)。Firefox 有 46 条传达了原意，MADLAD-400 3B 有 51 条。多译对了 5 条，模型权重却从 31 MiB 增至 2,823 MiB。在 RTX 5070 上运行 MADLAD 还额外占用了约 2.85 GiB 显存。其余三款 GPU 模型的得分都低于 Firefox。

例如，在提示指令不存在时，Firefox 把俄语“команда”译成了 **team**（队伍），MADLAD 则正确译成了 **command**（指令）。但在描述发动机熄火时，Firefox 译得更准确。因此我们保留了轻量的内置翻译引擎，让玩家自行接入喜欢的模型。这次测试没有评估在线 API。[CPU 测试结果](bench/RESULTS.md) · [CPU 上下文实验](bench/context-test.md)

</details>

菜单语言和翻译语言分别设置。离线中文使用简体中文；两个非英语语言之间的翻译会以英语为中转。上表的 31 MiB 是俄语 → 英语的示例，并非所有语言组合的总大小。

插件可以通过一次请求将整个对话框发送给 Chat Completions 服务，包括标题、按钮和需要滚动才能看到的列表行。各部分翻译完成后就会显示。新消息优先处理，在聊天记录还没翻译完时可能会单独发起请求。

翻译收到的聊天消息、发出的聊天消息和对话框回复时，Chat Completions 模型最多可以收到最近六条聊天原文，包括已有的独立前缀。当前翻译的消息不会在上文中重复出现。即使接收的消息由本机或其他服务翻译，或根本不翻译，发送时使用的模型仍可能收到这些记录。翻译对话框时，模型还可能收到窗口标题和列名。额外的上下文可能增加输入费用。

使用 Chat Completions 服务时，插件会保留已完成的译文，只重试缺失或无效的片段。遇到请求限流时，排队中的消息会等到暂停结束后继续处理。重试也可能计入 API 用量。

在线服务不可用时，本地备用会尝试使用已安装的模型。如果仍然无法翻译，收到的文字会保留原文，待发送的草稿不会发出。

## 快速开始

1. [下载 SAMPTranslator.zip](https://github.com/moreveal/samp-translator/releases/download/v2.4.0/SAMPTranslator.zip)，关闭 GTA，并移除旧版翻译器。
2. 将 `SAMPTranslator.asi` 放到 `gta_sa.exe` 所在目录。
3. 启动游戏，按 **Ctrl + Alt + T**。在菜单顶部的语言选择器中选择 **ZH**，然后检查 **服务器语言** 和 **你的语言**。插件会根据收到的聊天消息自动检测编码，按服务器保存稳定的结果，并在多条消息出现乱码时重新检测。如需添加翻译服务，请打开 **连接**。然后打开菜单顶部的总开关。

游戏、ASI 加载器和模型需要另行准备。本地翻译无需 API 密钥、Python、MoonLoader 或 SAMPFUNCS。[完整安装说明](INSTALL.zh-CN.md)

## 操作方式

| 操作 | 方法 |
| --- | --- |
| 打开或关闭设置 | 按 **Ctrl + Alt + T** 打开菜单，松开 **Esc** 关闭 |
| 查看原文 | 将鼠标移到聊天行上；眼睛图标用于切换此功能 |
| 发送译文 | 按 **Enter**；如果还在翻译，插件会等待最终结果 |
| 修改译文 | 点击草稿旁的 **↑**，修改输入框中的文字后按 **Enter** |
| 按原样发送输入内容 | 按 **Alt + Enter** |

聊天、对话框、玩家头顶的聊天气泡和 3D 标签会直接在原位置显示译文。翻译过程中保留原文。对话框回复翻译可以单独启用，密码字段不参与翻译。

开启发送聊天翻译后，草稿会显示**整条命令**：包含斜杠的第一个词保持原样，后面的内容按正常流程翻译。发送前请检查预览，尤其是服务器要求特定参数时。可以点击 **↑** 修改整行，或用 **Alt + Enter** 发送原文。在聊天中输入敏感信息前，请先关闭发送文字翻译。

如果菜单顶部的总开关已关闭，说明所有翻译功能都处于暂停状态，各项开关会保留自己的设置。点击功能名称或开关即可切换；将鼠标移到变暗的功能上，可以查看不可用的原因。

在兼容的聊天插件中，**屏幕文字** 开关也控制聊天设置、列表选项和任务提示的翻译。如果聊天插件限制了字符范围，翻译器会从所选字体中加载额外字符。只有内置字体可使用已安装的 Windows 字体补充缺失的字符。这些功能仍需在游戏内验证。

开启 **物体文字** 可翻译服务器绘制在招牌、告示牌等物体上的文字。这是实验功能，默认关闭，不会识别图片中的文字。如果译文放不下，或字体、Windows 代码页无法显示，插件会保留原文。

发送消息后的四秒内，如果聊天、聊天气泡或其他收到的文字中出现了刚发出的内容，插件会在对应位置恢复你原先输入的措辞；即使服务器省略了 `/ask` 之类的命令或数字 ID，也可以匹配。周围的文字仍会翻译。修改过的译文或拆分发送的消息会保留实际发出的部分。其他玩家在这四秒内发送的相同文字也可能匹配。

[玩家指南（英文）](docs/USAGE.md) · [翻译模型（英文）](docs/MODELS.md)

## 兼容性

目标客户端版本为 **SA-MP 0.3.7 R1、R2、R3-1、R4、R5-1 和 0.3.DL-1**。六个版本都有测试环境检查，**完整的游戏内验证仍未完成**。原生文字支持情况取决于界面元素和服务器。

中文菜单不代表所有服务器都能收发或显示中文。UTF-8 可以承载中文，旧编码可能无法发送中文译文。原生聊天和对话框的字形覆盖也由游戏控制，无法安全显示的内容会保留原文。

CEF 翻译属于实验功能。进程内适配器已在 CEF 140 和 150 的测试环境中检查；独立浏览器进程需要兼容的适配器。不同自定义启动器的兼容性各不相同，完整的游戏内验证仍待完成。详见 [CEF 兼容性说明（英文）](docs/cef.md)。

[验证状态（英文）](docs/VALIDATION.md) · [反馈问题](https://github.com/moreveal/samp-translator/issues)

<sub>[构建与测试（英文）](docs/BUILD.md) · [第三方声明](THIRD-PARTY.txt)</sub>

<sub>[Lobe Icons](https://github.com/lobehub/lobe-icons) · [LibreTranslate](https://github.com/LibreTranslate/LibreTranslate)</sub>
