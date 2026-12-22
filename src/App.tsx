import { getCurrentWindow } from "@tauri-apps/api/window";
import { MainWindow } from "./components/MainWindow";
import { PillOverlay } from "./components/PillOverlay";

const windowLabel = getCurrentWindow().label;

if (windowLabel === "pill") {
  document.documentElement.classList.add("pill-window");
}

function App() {
  return windowLabel === "pill" ? <PillOverlay /> : <MainWindow />;
}

export default App;
