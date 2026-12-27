import { createApp } from "vue";
import App from "./App.vue";
import { router } from "./router";
import { initTheme } from "./composables/theme";
import "./styles.css";

initTheme();
createApp(App).use(router).mount("#app");