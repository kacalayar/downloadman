import { getCurrentWindow } from "@tauri-apps/api/window";
import { Component, type ErrorInfo, type ReactNode, useEffect } from "react";
import { useDownloadStore } from "./store/downloads";
import { MainWindow } from "./views/MainWindow";
import { NewDownloadDialog } from "./views/NewDownloadDialog";
import { ProgressWindow } from "./views/ProgressWindow";

class ErrorBoundary extends Component<
  { children: ReactNode },
  { hasError: boolean; message: string }
> {
  state = { hasError: false, message: "" };

  static getDerivedStateFromError(error: Error) {
    return { hasError: true, message: error?.message || String(error) };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("UI error boundary caught:", error, info);
  }

  render() {
    if (!this.state.hasError) return this.props.children;
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-surface p-6 text-center text-fg">
        <div className="text-sm font-semibold text-rose-500">Something went wrong</div>
        <div className="max-w-md break-words rounded border border-border bg-surface-elevated p-3 text-xs text-fg-muted">
          {this.state.message}
        </div>
        <button
          type="button"
          onClick={() => void getCurrentWindow().close()}
          className="rounded-md bg-accent px-4 py-1.5 text-xs font-medium text-white hover:bg-accent-hover"
        >
          Close Window
        </button>
      </div>
    );
  }
}

export function App() {
  const params = new URLSearchParams(window.location.search);
  const view = params.get("view") ?? "main";
  const token = params.get("token");
  const downloadId = params.get("id");
  const init = useDownloadStore((s) => s.init);

  useEffect(() => {
    if (view !== "main") return;
    let cleanup: (() => void) | undefined;
    void init()
      .then((fn) => {
        cleanup = fn;
      })
      .catch((err) => {
        console.error("Failed to initialize store:", err);
      });
    return () => {
      if (cleanup) cleanup();
    };
  }, [view, init]);

  return (
    <ErrorBoundary>
      {view === "new-download" ? (
        <NewDownloadDialog token={token} />
      ) : view === "progress" && downloadId ? (
        <ProgressWindow downloadId={downloadId} />
      ) : (
        <MainWindow />
      )}
    </ErrorBoundary>
  );
}
