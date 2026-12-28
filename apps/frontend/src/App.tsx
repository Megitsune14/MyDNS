import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { createQueryClient } from "@/api/client";
import { StarrySky } from "@/components/StarrySky";
import { ThemeProvider } from "@/components/ThemeProvider";
import { router } from "@/router";

const queryClient = createQueryClient();

const App = () => {
  return (
    <QueryClientProvider client={queryClient}>
      <ThemeProvider>
        <StarrySky>
          <RouterProvider router={router} />
        </StarrySky>
      </ThemeProvider>
    </QueryClientProvider>
  );
};

export default App;
