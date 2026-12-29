import "./i18n/startup.ts";
import "./theme/startup.ts";
import { QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./index.css";
import { applyStylesheet } from "./appStylesheet.ts";
import { ensureSession, useSession } from "./auth/session.ts";
import { followAccountLocale } from "./i18n/account.ts";
import { queryClient } from "./queryClient.ts";
import { router } from "./routes.tsx";
import { followStarterNames } from "./servers/starterNames.ts";
import { ThemeController } from "./theme/ThemeController.tsx";
import { InterfacePreferences } from "./interface/InterfacePreferences.tsx";
import { trackInstallation } from "./pwa/install.ts";
import { startPwa } from "./pwa/start.ts";
import { followSavedConversations } from "./saved/sync.ts";
import { followShare } from "./share/follow.ts";
import { watchLiveDucking } from "./voice/liveDucking.ts";
import { watchSpeaking } from "./voice/speaking.ts";

const styled = applyStylesheet();
const stopInstallTracking = trackInstallation(window);
if (import.meta.hot) import.meta.hot.dispose(stopInstallTracking);
const stopSpeaking = watchSpeaking();
if (import.meta.hot) import.meta.hot.dispose(stopSpeaking);
const stopLiveDucking = watchLiveDucking();
if (import.meta.hot) import.meta.hot.dispose(stopLiveDucking);
startPwa({
  user: () => useSession.getState().user?.id,
  navigate: (to) => router.navigate(to),
});

const stopLocale = followAccountLocale();
if (import.meta.hot) import.meta.hot.dispose(stopLocale);
const stopStarterNames = followStarterNames(queryClient);
if (import.meta.hot) import.meta.hot.dispose(stopStarterNames);
const stopSaved = followSavedConversations(queryClient);
if (import.meta.hot) import.meta.hot.dispose(stopSaved);
const stopShare = followShare();
if (import.meta.hot) import.meta.hot.dispose(stopShare);

// Kick off the session bootstrap in parallel with the first render; the
// route guards await the same promise instead of starting a second request.
void ensureSession();

const root = document.getElementById("root");
if (!root) {
  throw new Error("root element missing");
}

void styled.then(() =>
  createRoot(root).render(
    <StrictMode>
      <ThemeController />
      <InterfacePreferences />
      <QueryClientProvider client={queryClient}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </StrictMode>,
  ),
);
