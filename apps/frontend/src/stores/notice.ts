import { create } from "zustand";

interface NoticeStore {
  error: string | null;
  showError: (error: string) => void;
  clear: () => void;
}

export const useNoticeStore = create<NoticeStore>((set) => ({
  error: null,
  showError: (error) => set({ error }),
  clear: () => set({ error: null }),
}));
