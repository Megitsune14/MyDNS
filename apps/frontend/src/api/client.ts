import { MutationCache, QueryClient } from "@tanstack/react-query";
import { useNoticeStore } from "@/stores/notice";

declare module "@tanstack/react-query" {
  interface Register {
    mutationMeta: { showsOwnError?: boolean };
  }
}

export const createQueryClient = () =>
  new QueryClient({
    defaultOptions: { queries: { retry: 1, staleTime: 30000 } },
    mutationCache: new MutationCache({
      onMutate: () => useNoticeStore.getState().clear(),
      onError: (error, _variables, _onMutateResult, mutation) => {
        if (!mutation.meta?.showsOwnError) useNoticeStore.getState().showError(error.message);
      },
    }),
  });
