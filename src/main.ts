import { createApp } from "vue";
import "./console/styles/tokens.css";
import "./console/styles/base.css";
import "./console/styles/shell.css";
import "./console/styles/controls.css";
import "./console/styles/views.css";
import App from "./App.vue";
import { initPrefs } from "./console/prefs";
import { startEngine } from "./console/store/engine";

async function bootstrap(): Promise<void> {
  initPrefs();
  await startEngine();
  createApp(App).mount("#app");
}

void bootstrap();
