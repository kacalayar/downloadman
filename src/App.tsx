import { useEffect } from "react";
import { useDownloadStore } from "./store/downloads";
import { MainWindow } from "./views/MainWindow";
import { NewDownloadDialog } from "./views/NewDownloadDialog";
import { ProgressWindow } from "./views/ProgressWindow";

export function App() {
  const params = new URLSearchParams(window.location.search);
  const view = params.get("view") ?? "main";
  const token = params.get("token");
  const downloadId = params.get("id");
  const init = useDownloadStore((s) => s.init);

  useEffect(() => {
    if (view !== "main") return;
    let cleanup: (() => void) | undefined;
    void init().then((fn) => {
      cleanup = fn;
    });
    return () => {
      if (cleanup) cleanup();
    };
  }, [view, init]);

  if (view === "new-download") {
    return <NewDownloadDialog token={token} />;
  }
  if (view === "progress" && downloadId) {
    return <ProgressWindow downloadId={downloadId} />;
  }
  return <MainWindow />;
}
