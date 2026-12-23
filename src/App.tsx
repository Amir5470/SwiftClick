import { Suspense, lazy } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PillOverlay } from "./components/PillOverlay";

const MainWindow = lazy(() =>
  import("./components/MainWindow").then((m) => ({ default: m.MainWindow })),
);

const windowLabel = getCurrentWindow().label;

if (windowLabel === "pill") {
  document.documentElement.classList.add("pill-window");
}

function App() {
  if (windowLabel === "pill") {
    return <PillOverlay />;
  }

  return (
    <Suspense fallback={null}>
      <MainWindow />
    </Suspense>
  );
}

export default App;
