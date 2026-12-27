import { closeMainWindow, getSelectedText, LaunchProps, open, showHUD } from "@raycast/api";

const MAX_ANALYZE_CHARS = 4000;
const MAX_DEEP_LINK_URL_BYTES = 32768;

interface AnalyzeArguments {
  text?: string;
}

export default async function Command(props: LaunchProps<{ arguments: AnalyzeArguments }>) {
  let raw = props.arguments.text?.trim() ?? "";
  if (!raw) {
    try {
      raw = (await getSelectedText()).trim();
    } catch {
      raw = "";
    }
  }
  if (!raw) {
    await showHUD("No text provided or selected");
    return;
  }
  if (raw.length > MAX_ANALYZE_CHARS) {
    await showHUD(`Text exceeds ${MAX_ANALYZE_CHARS} characters`);
    return;
  }
  const url = `grammatical-analysis://analyze?text=${encodeURIComponent(raw)}&sourceApp=Raycast`;
  if (url.length > MAX_DEEP_LINK_URL_BYTES) {
    await showHUD(`Encoded URL exceeds ${MAX_DEEP_LINK_URL_BYTES} bytes`);
    return;
  }
  await closeMainWindow();
  await open(url);
}
