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

  // Accessibility labels (zh-CN, matching <html lang="zh-CN">)
  a11y: {
    // App chrome
    workspaceMode: "工作区模式",
    wordLookupInput: "输入要查询的英文单词或短语",
    sentenceAnalyzeInput: "输入要分析的英文句子",
    actionSelect: "分析动作",
    providerSelect: "选择模型服务",
    providerModels: "可用模型列表",
    themeSelect: "主题配色",
    themeOptions: "主题配色选项",

    // Selection pill
    selectionActions: "划词操作",
    dismissSelectionPopup: "关闭划词浮窗",

    // UnifiedCard
    speakSentence: "朗读原句",
    constituentNote: (title: string) => `成分说明 · ${title}`,
    closeConstituentNote: "关闭成分说明",
    patternBreakdown: "句型结构分解",
    parseViewToggle: "切换句法解析视角",
    primaryParseView: "主解析视角",
    alternativeParseView: "备选解析视角",
    generateAlternativeParse: "生成备选解析",
    cancelAlternativeParse: "取消生成备选解析",
    parseContrastSummary: "主备解析结构差异",

    // WordPopover & WordLookupCard
    pinWindow: "固定窗口",
    closeLookupPopover: "关闭查词浮窗",
    dictionarySources: "词典来源",
    wordLookupResult: "查词结果",
    pronounceWord: (word: string) => `朗读 ${word}`,
    viewWordMeta: "查看词条详情",
    generatingContextGloss: "正在生成语境释义",
    wordDetailsAndFollowup: "词条详情与追问",
    wordFollowup: "词语追问",
    wordForms: "词形变化",
    presetFollowupQuestions: "快捷追问问题",
    customFollowupQuestion: "自定义追问问题",
    generatingFollowupAnswer: "正在生成追问回答",
    encounterTimeline: (word: string) => `${word} 的历史语境时间线`,
    toggleEncounterTimeline: (word: string) => `展开或收起 ${word} 的历史语境时间线`,
    analyzeEncounterSentence: "分析此句句型",
    syncWordToAnki: (word: string) => `将 ${word} 同步到 Anki`,

    // Settings -> GeneralTab
    backgroundSelectionAssistant: "后台划词助手",
    windowMaterial: "窗口材质",
    frostedGlassWindow: "毛玻璃窗口",
    mainWindowSizePreset: "主窗口默认尺寸",
    ttsAccent: "离线发音口音",
    ocrGlobalShortcut: "截图 OCR 全局快捷键",
    backupFilePath: "备份文件路径",
    snapshotFilePath: "JSON 快照文件路径",
    snapshotImportMode: "JSON 快照导入模式",
    useIcloudSnapshotDir: "保存到 iCloud Drive 快照文件夹",
    exportJsonSnapshot: "导出 JSON 便携快照",
    importJsonSnapshot: "导入 JSON 便携快照",
    checkLatestRelease: "检查最新版本",
    copyUpdateCommand: "复制更新命令",

    // Settings -> ProvidersTab
    configuredProviders: "已配置的模型服务",
    vendorModels: "预设模型列表",

    // Settings -> VocabTab
    vocabReviewFilters: "查词记录筛选",
    filterWordLookups: "筛选单词、原型或释义",
    contextualReviewStory: "语境复习短文",
    closeReviewStory: "关闭复习短文",
    wordContexts: (word: string) => `查看 ${word} 的语境原句`,
    deleteWord: (word: string) => `删除 ${word}`,
    rateMastered: (word: string) => `已掌握 ${word}`,
    rateVague: (word: string) => `仍模糊 ${word}`,

    // Settings -> WordSettingsTab
    wordLookupFastModel: "查词独立快模型",
    wordEscalationDeepModel: "深度辨析强模型",
    heuristicGlossMode: "启发式释义模式",
    mdictDropzone: "本地 MDict 词典拖放安装区",
    mdictImportProgress: "MDict 词典导入进度",
    toggleDictionary: (title: string) => `切换词典 ${title}`,
    removeDictionary: (title: string) => `移除词典 ${title}`,
    privacyBlacklistApps: "隐私应用黑名单",
    setupReadinessChecklist: "配置与权限就绪检查",
    surfaceFidelityWarning: "原文保真度警告",
    settingsDialog: "设置",
    settingsSections: "设置分区",
  },
} as const;
