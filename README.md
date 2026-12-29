# Grammatical Analysis

在 Mac 上读英文时，选中一句话，折叠从句，找出主语和谓语。遇到一词多义，还可以把单词放回原句，结合上下文判断它的意思。

https://github.com/user-attachments/assets/37ecf84e-2f5e-45e7-987f-95f85fe1fa15

宣传片 · 30 秒 · 1080p · [下载 4K 原片（MP4，约 39 MB）](https://github.com/Quentinbest/grammatical-analysis/raw/refs/heads/main/docs/media/grammatical-analysis.mp4)

[入门教程](#入门教程) · [操作指南](#操作指南) · [技术参考](#技术参考) · [工作原理](#工作原理)

## 入门教程

### 找出宣传片里的主句谓语

> The light that slips through the trees turns the river gold.

句子里有两个动词，*slips* 和 *turns*。做完这次练习，你就能指出哪个动词支配整句话，并解释 *gold* 描述的是什么。

#### 1. 启动本地模型和桌面应用

本例使用 macOS、Xcode 命令行工具、Node.js 22、pnpm 12、稳定版 Rust 和 Ollama。先打开 Ollama，在终端下载项目预设的模型。首次下载需要联网。

```sh
ollama pull qwen2.5:14b
```

下载完成后，从源码启动应用。首次构建需要下载并编译 Rust 依赖。

```sh
git clone https://github.com/Quentinbest/grammatical-analysis.git
cd grammatical-analysis
pnpm install --frozen-lockfile
pnpm tauri dev
```

看到「句型分析」输入框后，在窗口底部的模型菜单里选择 Ollama 的 **Qwen 2.5 14B**。这次直接粘贴例句即可，无需开启跨应用划词。

#### 2. 读一遍完整句子

把上面的例句粘贴到「句型分析」，点击「分析」。在「主干框架」里找到 *The light*，再看下方的关系子句。*slips* 的主语是 *that*，它指向前面的 *The light*。

![完整句型分析，主干框架列出 The light、turns、the river、gold，关系子句单列 that 和 slips](docs/media/sentence.png)

#### 3. 折叠从句，验证你的判断

点击「折叠修饰看主干」，跳过绿色标记，读出剩下的部分。

> The light **turns** the river gold.

![折叠后，关系子句缩成一个标记，主句谓语 turns 清晰可见](docs/media/fold.png)

主句谓语是 **turns**。这里的 *turns* 表示“使……变成”，*gold* 描述河面呈现的颜色，是宾语 *the river* 的补语。点击「展开全部从句」，再读一遍全句，看看 *that slips through the trees* 怎样限定这道光。

> 截图使用项目界面组件和示例数据生成。不同模型给出的分组、译文和讲解可能略有差异。

## 操作指南

### 安装与更新（macOS 未公证直发版）

在配置 Apple Developer ID 证书前，GitHub Releases 发布的 Universal DMG 使用 ad-hoc 签名。

**通过 Homebrew 安装**

```sh
brew tap quentinbest/tap
brew install --cask quentinbest/tap/grammatical-analysis
```

如果 Homebrew 提示软件源不受信任，请先查看 [Cask 安装脚本](https://github.com/Quentinbest/homebrew-tap/blob/main/Casks/grammatical-analysis.rb)。确认可信后，运行 `brew trust --cask quentinbest/tap/grammatical-analysis` 并重试安装。

**通过 Homebrew 升级**

```sh
brew update
brew upgrade --cask quentinbest/tap/grammatical-analysis
```

**手动安装**　从 [GitHub Releases](https://github.com/Quentinbest/grammatical-analysis/releases/latest) 下载通用 DMG，打开后将应用拖入「应用程序」文件夹。

**首次打开**　如果 macOS 提示无法验证开发者，请先确认应用来自官方发布页且你信任该版本，再按照 [Apple 的安全打开指南](https://support.apple.com/zh-cn/102445) 前往「系统设置 → 隐私与安全性」，点按「仍要打开」。如果系统报告应用已损坏或含有恶意软件，请停止安装。

**升级后的辅助功能权限**　ad-hoc 签名在每个版本都会变化。升级后请在「系统设置 → 隐私与安全性 → 辅助功能」重新勾选 Grammatical Analysis。应用内「设置 → 通用 → 版本与更新」可以检查最新版本。

### 在其他应用里划词

在「设置 → 通用」开启「后台划词助手」。回到阅读窗口，选中英文，在浮动按钮中点击「查词」或「句型」。

如果快捷键无法获取选区，在「系统设置 → 隐私与安全性 → 辅助功能」中允许应用或启动它的终端访问。也可以手动复制句子，在「句型分析」空白页点击「分析当前剪贴板」。

### 判断一个单词在原句里的意思

在「词语释义」中输入 `sanction`，点击「查词」。如果卡片没有带出原句，点击「补充原句」，粘贴下面这句话，再点击「精讲」。

> The board refused to sanction the overrun.

在这里，董事会拒绝**批准**超支。对照下方词典里的“批准”和“制裁”，再用「追问」索要一个表示“制裁”的例句。想拆解整个句子时，点击「句型分析此句」。

![sanction 查词卡片，显示原句、语境义“批准”、追问入口及 ECDICT 的多个义项](docs/media/word.png)

### 离线查词或导入自己的词典

- **使用 ECDICT**　首次查词时按提示点击「下载离线词典」。下载完成后，在「设置 → 词典与隐私 → 查词独立快模型」选择「仅使用离线词典（不调用大模型）」。
- **导入 MDict**　在「设置 → 词典与隐私」点击「从 Finder 选择词典文件」，或拖入 `.mdx` 文件。配套的同名 `.mdd` 资源包放在同一目录即可。
- **排除敏感应用**　在「词典与隐私」的黑名单中每行填写一个应用名或 Bundle ID，点击「保存隐私黑名单」，停用这些应用中的自动划词。

### 换用其他模型

打开「设置 → 模型服务」，选择已有配置或点击「添加模型」。填写服务提供的模型 ID、Base URL 和所需的 API Key，点击「保存配置」，再回到主窗口底部选择该模型。若本地模型连接失败，先确认服务正在运行，并用 `ollama list` 核对 Ollama 模型名称。

## 技术参考

| 入口 | 用途 |
| --- | --- |
| `⌥ E` 或 `⌘ ⇧ E` | 在 macOS 上捕获当前选区 |
| `⌘ ,` | 打开「设置与历史」 |
| `grammatical-analysis://` | 从 PopClip、Raycast 或终端触发分析与查词，见[外部集成指南](docs/integrations.md) |
| 设置 → 分析历史 / 查词记录 | 分别查看句子和词语的历史记录 |
| S / V / O / C | 主语 / 谓语 / 宾语 / 补语 |

| 开发命令 | 用途 |
| --- | --- |
| `pnpm tauri dev` | 启动含 Rust 后端的桌面应用 |
| `pnpm dev` | 仅启动 Vite 前端，默认端口为 1420 |
| `pnpm check` | 检查仓库约束、TypeScript 类型、前端构建和 Vitest 测试 |
| `cargo test --manifest-path src-tauri/Cargo.toml` | 运行 Rust 测试，依赖已缓存时可加 `--offline` |
| `pnpm tauri build` | 构建 macOS 应用和 DMG 安装包 |

[打包配置](src-tauri/tauri.conf.json)将最低系统版本设为 macOS 11。内置[模型预设](src/domain/default-providers.json)包括 Ollama（`http://localhost:11434`）和 LM Studio（`http://localhost:1234/v1`）。配置和历史记录保存在应用数据目录的 SQLite 文件 `grammatical_analysis.db` 中。

## 工作原理

### 为什么折叠后还能看出句子结构？

模型把主句成分和从句分别标记在同一份[结构化卡片](src/domain/types.ts)里。前端[解析结果](src/domain/parseCard.ts)后，按这些标记绘制原句和句型框架。折叠时，界面只把从句换成占位标记，保留它在原句中的位置。展开和折叠都无需再次请求模型。

分析方法沿用 `english-structure-coach` 的[教学思路](prompts/teaching-method.md)。应用通过[本地 BM25 检索](src-tauri/src/retrieval/bm25/)从内置[语法参考卡](knowledge/cards/)中查找相关规则，也可查阅[语法规则的适用边界](prompts/book-caveats.md)。

### 哪些内容会离开电脑？

离线词典在本机查询。句型分析和语境精讲会把所需文本交给选定的模型服务。选择云端服务时，原句等内容会发送到该服务。若要在本机完成分析，请让句型分析和查词使用本地模型，并检查「深度辨析强模型」的设置。仅开启离线查词不会改变句型分析的模型。

更多实现细节见[架构设计](docs/architecture.md)。自定义动作模板的设计参考了 [Read Frog](https://github.com/mengxi-ream/read-frog) 的 Custom AI Actions。
