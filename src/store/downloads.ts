import { create } from "zustand";
import { applyTheme } from "../lib/format";
import { api } from "../lib/tauri";
import type {
  AppSettings,
  CategoryRule,
  DownloadQueue,
  DownloadSnapshot,
  FilterKey,
} from "../lib/types";

interface DownloadStore {
  items: DownloadSnapshot[];
  queues: DownloadQueue[];
  categories: CategoryRule[];
  settings: AppSettings | null;
  filter: FilterKey;
  search: string;
  selectedId: string | null;
  initialized: boolean;
  setFilter: (filter: FilterKey) => void;
  setSearch: (search: string) => void;
  setSelectedId: (id: string | null) => void;
  setItems: (items: DownloadSnapshot[]) => void;
  removeItem: (id: string) => void;
  setSettings: (settings: AppSettings) => void;
  setQueues: (queues: DownloadQueue[]) => void;
  init: () => Promise<() => void>;
}

export const useDownloadStore = create<DownloadStore>((set, get) => ({
  items: [],
  queues: [],
  categories: [],
  settings: null,
  filter: "all",
  search: "",
  selectedId: null,
  initialized: false,

  setFilter: (filter) => set({ filter }),
  setSearch: (search) => set({ search }),
  setSelectedId: (selectedId) => set({ selectedId }),
  setItems: (items) => set({ items }),
  removeItem: (id) =>
    set((state) => ({
      items: state.items.filter((i) => i.id !== id),
      selectedId: state.selectedId === id ? null : state.selectedId,
    })),
  setSettings: (settings) => {
    applyTheme(settings.theme);
    set({ settings });
  },
  setQueues: (queues) => set({ queues }),

  init: async () => {
    const [items, queues, categories, settings] = await Promise.all([
      api.listDownloads(),
      api.listQueues(),
      api.listCategories(),
      api.getSettings(),
    ]);
    applyTheme(settings.theme);
    set({ items, queues, categories, settings, initialized: true });

    const unlistenSnap = await api.onSnapshots((next) => {
      get().setItems(next);
    });
    const unlistenRemoved = await api.onRemoved((id) => {
      get().removeItem(id);
    });

    return () => {
      unlistenSnap();
      unlistenRemoved();
    };
  },
}));
