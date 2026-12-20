export type KnownErrorCode =
  | "unauthorized"
  | "rate-limited"
  | "timeout"
  | "cancelled"
  | "network"
  | "protocol"
  | "auth"
  | "provider"
  | "storage"
  | "transport";

export type ErrorRecoveryKind = "open-settings" | "retry" | "none";

export interface PresentedError {
  readonly title: string;
  readonly guidance: string;
  readonly recovery: ErrorRecoveryKind;
  readonly rawCode: string | null;
  readonly rawMessage: string;
}

interface ErrorCopy {
  readonly title: string;
  readonly guidance: string;
  readonly recovery: ErrorRecoveryKind;
}

const KNOWN_ERROR_COPY: Readonly<Record<KnownErrorCode, ErrorCopy>> = {
  unauthorized: {
    title: "API Key 无效或未配置",
    guidance: "请前往设置检查当前模型的 API Key 是否已填写、是否过期或具备访问权限。",
    recovery: "open-settings",
  },
  auth: {
    title: "身份验证失败",
    guidance: "请前往设置核对当前模型的 API Key 与鉴权配置后重试。",
    recovery: "open-settings",
  },
  "rate-limited": {
    title: "请求过于频繁",
    guidance: "已触发模型服务商的速率限制，请稍等片刻后重试，或切换其他可用模型。",
    recovery: "retry",
  },
  timeout: {
    title: "请求超时",
    guidance: "模型响应时间过长，请检查网络连接或稍后重试。",
    recovery: "retry",
  },
  network: {
    title: "网络连接失败",
    guidance: "无法连接到模型服务，请检查网络设置、代理配置或本地服务是否已启动。",
    recovery: "retry",
  },
  transport: {
    title: "数据传输中断",
    guidance: "与服务端的连接意外中断，请检查网络状态后重试。",
    recovery: "retry",
  },
  protocol: {
    title: "响应格式异常",
    guidance: "返回的数据不符合预期格式，可重试请求或检查所选模型的接口协议配置。",
    recovery: "retry",
  },
  provider: {
    title: "模型服务异常",
    guidance: "当前模型配置不可用或服务端返回错误，请稍后重试或切换其他模型。",
    recovery: "retry",
  },
  storage: {
    title: "本地数据读写失败",
    guidance: "无法读取或保存本地配置与记录，请重试；若问题持续，请检查应用数据目录权限。",
    recovery: "retry",
  },
  cancelled: {
    title: "请求已取消",
    guidance: "本次操作已被中止，如需继续请重新发起。",
    recovery: "none",
  },
};

const GENERIC_ERROR_COPY: ErrorCopy = {
  title: "操作未能完成",
  guidance: "发生未预期的错误，请重试或展开下方技术详情排查原因。",
  recovery: "retry",
};

function lookupKnownError(code: string): ErrorCopy | undefined {
  if (!Object.prototype.hasOwnProperty.call(KNOWN_ERROR_COPY, code)) {
    return undefined;
  }
  return KNOWN_ERROR_COPY[code as KnownErrorCode];
}

export function presentError(code: string | null | undefined, message: string): PresentedError {
  const trimmed = typeof code === "string" ? code.trim() : "";
  const rawCode = trimmed.length > 0 ? trimmed : null;
  const copy = rawCode !== null ? (lookupKnownError(rawCode) ?? GENERIC_ERROR_COPY) : GENERIC_ERROR_COPY;
  return {
    title: copy.title,
    guidance: copy.guidance,
    recovery: copy.recovery,
    rawCode,
    rawMessage: message,
  };
}
