export const UI_COPY = {
  // Shared actions and states
  analyze: "分析",
  cancel: "取消",
  close: "关闭",
  saving: "保存中…",
  enabled: "已开启",
  disabled: "已关闭",
  on: "开",
  off: "关",
  expand: "展开",
  collapse: "收起",

  // Topbar, pill, and footer
  modeGrammar: "句型分析",
  pillWord: "查词",
  pillGrammar: "句型",
  sentenceInputPlaceholder: "粘贴英文句子，或在任意应用中划词…",
  settings: "设置",
  settingsButtonTitle: "设置 (Cmd+,)",

  // Grammar stage empty state
  emptyStateBeforeAction: "在任意应用中选中英文句子后点击 ",
  emptyStateBetweenActionAndShortcut: "，按 ",
  emptyStateAfterShortcut: "，或在上方输入句子。",

  // Settings drawer header and tabs
  settingsTitle: "设置与历史",
  tabGeneral: "通用",
  tabProviders: "模型服务",
  tabActions: "动作",
  tabHistory: "分析历史",
  tabVocab: "查词记录",
  tabWordSettings: "词典与隐私",

  // General tab
  selectionAssistantTitle: "后台划词助手",
  selectionAssistantDesc: "在其他应用中选中英文时显示悬浮确认胶囊",
  selectionPermissionMissing:
    "未获得 macOS 辅助功能权限，划词胶囊暂未生效。请点击“打开系统设置”授权后重新检测。",
  selectionTapInactive:
    "事件监听尚未就绪。若刚更新版本，请在系统设置“辅助功能”中先点击“−”删除旧条目再重新添加并重启应用。",
  openPrivacySettings: "打开系统设置",
  recheckPermission: "重新检测",
  frostedGlassTitle: "毛玻璃窗口材质",

  // Providers tab
  addProvider: "+ 添加模型",
  newProvider: "新建模型",
  quickPresets: "快捷预设：",
  vendorModels: "预设模型：",
  displayName: "显示名称",
  displayNamePlaceholder: "例如：OpenAI · GPT-6.2 Sol",
  modelId: "模型 ID",
  baseUrl: "Base URL",
  apiKey: "API Key",
  apiKeySavedHint: "（已保存，输入新值可替换）",
  apiKeyOptionalHint: "（可选）",
  advanced: "高级设置",
  providerKind: "协议类型",
  providerKindOllama: "Ollama（本地）",
  providerKindOpenAiCompatible: "OpenAI 兼容（本地 / 云端）",
  providerKindAnthropic: "Anthropic（云端）",
  apiKeyRef: "API Key 引用",
  apiKeyRefPlaceholder: "key:openai（本地 LM Studio 可留空）",
  saveProvider: "保存配置",
  providerIdRequired: "模型服务 ID 不能为空。",
  providerFieldsRequired: "请填写显示名称、Base URL 和模型 ID。",
  providerSavedPrefix: "已保存模型配置",

  // Actions and history tabs
  addCustomAction: "+ 添加自定义动作",
  actionName: "动作名称",
  actionNamePlaceholder: "例如：精简 HTML 卡片",
  renderMode: "渲染模式",
  renderModeUnified: "三层结构化卡片",
  renderModeCustomHtml: "自定义 HTML 沙箱（DOMPurify + Shadow DOM）",
  systemPrompt: "系统提示词",
  htmlTemplateLabel: "HTML 模板（支持 {{sourceText}} 和 {{content}}）",
  cssTemplateLabel: "CSS 模板（作用于 Shadow DOM 内）",
  saveAction: "保存动作",
  actionIdRequired: "动作 ID 不能为空。",
  actionNameRequired: "动作名称不能为空。",
  actionSavedPrefix: "已保存动作",
  noSavedAnalyses: "暂无分析记录。",
} as const;
