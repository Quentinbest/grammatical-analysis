import { closeMainWindow, getSelectedText, LaunchProps, open, showHUD } from "@raycast/api";

const MAX_LOOKUP_CHARS = 128;

interface LookupArguments {
  text?: string;
}

export default async function Command(props: LaunchProps<{ arguments: LookupArguments }>) {
  let raw = props.arguments.text?.trim() ?? "";
  if (!raw) {
    try {
      raw = (await getSelectedText()).trim();
    } catch {
      raw = "";
    }
  }
  if (!raw) {
    await showHUD("No word provided or selected");
    return;
  }
  if (raw.length > MAX_LOOKUP_CHARS) {
    await showHUD(`Lookup text exceeds ${MAX_LOOKUP_CHARS} characters`);
    return;
  }
  const url = `grammatical-analysis://lookup?text=${encodeURIComponent(raw)}&sourceApp=Raycast`;
  await closeMainWindow();
  await open(url);
}
