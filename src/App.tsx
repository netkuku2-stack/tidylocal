import { useEffect, useState } from "react";
import { CommandPalette } from "@/components/CommandPalette";
import { OnboardingModal } from "@/components/OnboardingModal";
import { Sidebar } from "@/components/Sidebar";
import { TopBar } from "@/components/TopBar";
import { Toast } from "@/components/ui/Toast";
import { HistoryPage } from "@/pages/HistoryPage";
import { OrganizePage } from "@/pages/OrganizePage";
import { SearchPage } from "@/pages/SearchPage";
import { SettingsPage } from "@/pages/SettingsPage";
import { WatchPage } from "@/pages/WatchPage";
import { AppStoreProvider, useApp } from "@/store/AppStore";

function Workspace() {
  const { activePage, settings } = useApp();
  const [paletteOpen, setPaletteOpen] = useState(false);

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        // Keep the first-run modal unobstructed until it is dismissed.
        if (settings.hasCompletedOnboarding) setPaletteOpen((open) => !open);
      }
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [settings.hasCompletedOnboarding]);

  return (
    <div className="relative flex h-screen w-screen overflow-hidden bg-canvas text-ink">
      <Sidebar />
      <main className="flex min-w-0 flex-1 flex-col">
        <TopBar onOpenPalette={() => setPaletteOpen(true)} />
        {activePage === "organize" && <OrganizePage />}
        {activePage === "search" && <SearchPage />}
        {activePage === "watch" && <WatchPage />}
        {activePage === "history" && <HistoryPage />}
        {activePage === "settings" && <SettingsPage />}
      </main>
      <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      <OnboardingModal />
      <Toast />
    </div>
  );
}

export default function App() {
  return (
    <AppStoreProvider>
      <Workspace />
    </AppStoreProvider>
  );
}
