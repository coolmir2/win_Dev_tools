<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { AlertCircle, FolderCog, Pencil, Plus, RefreshCw, Save, Trash2, X } from "lucide-vue-next";
import { api } from "@/api";
import { confirmAction } from "@/composables/confirm";
import { toast, toastError } from "@/composables/toast";
import type { EnvVar, EnvSnapshot } from "@/types";

const snap = ref<EnvSnapshot | null>(null);
const scope = ref<"user" | "system">("user");
const loading = ref(false);
const search = ref("");
const editOpen = ref(false);
const editName = ref("");
const editValue = ref("");
const editIsNew = ref(true);

const saving = ref(false);
const pathDraft = ref<string[]>([]);
const newEntry = ref("");
const pathDirty = computed(() => {
  const origin = (vars.value.find((v) => v.name.toLowerCase() === "path")?.pathEntries || []).map((p) => p.raw);
  return JSON.stringify(origin) !== JSON.stringify(pathDraft.value);
});

const vars = computed<EnvVar[]>(() => (snap.value ? (scope.value === "user" ? snap.value.user : snap.value.system) : []));
const pathVar = computed(() => vars.value.find((v) => v.name.toLowerCase() === "path"));
const filtered = computed(() => {
  const kw = search.value.trim().toLowerCase();
  if (!kw) return vars.value;
  return vars.value.filter((v) => v.name.toLowerCase().includes(kw) || v.value.toLowerCase().includes(kw));
});

async function load() {
  loading.value = true;
  try {
    snap.value = await api.listEnvVars();
    syncPathDraft();
  } catch (e) {
    toastError(e);
  } finally {
    loading.value = false;
  }
}

function syncPathDraft() {
  pathDraft.value = (pathVar.value?.pathEntries || []).map((p) => p.raw);
}

watch(scope, syncPathDraft);
watch(() => snap.value, syncPathDraft);

async function setScope(next: "user" | "system") {
  if (next === scope.value) return;
  if (pathDirty.value) {
    const ok = await confirmAction({
      title: "切换作用域",
      message: "PATH 编辑尚未保存，切换后将丢弃当前修改。",
      danger: true,
      confirmText: "丢弃并切换",
    });
    if (!ok) return;
  }
  scope.value = next;
}

async function openEnvPanel() {
  try {
    await api.openEnvEditor();
  } catch (e) {
    toastError(e);
  }
}

function openEdit(v?: EnvVar) {
  if (v && v.name.toLowerCase() === "path") {
    document.getElementById("path-editor")?.scrollIntoView({ behavior: "smooth", block: "center" });
    return;
  }
  editIsNew.value = !v;
  editName.value = v?.name || "";
  editValue.value = v?.value || "";
  editOpen.value = true;
}

async function saveVar() {
  if (saving.value) return;
  if (!editName.value.trim()) {
    toast("变量名不能为空", "warn");
    return;
  }
  saving.value = true;
  try {
    const msg = await api.setEnvVar(scope.value, editName.value.trim(), editValue.value);
    editOpen.value = false;
    toast(msg, "ok");
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    saving.value = false;
  }
}

async function removeVar(v: EnvVar) {
  const ok = await confirmAction({
    title: "删除环境变量",
    message: `确定删除 ${scope.value === "user" ? "用户" : "系统"}变量 ${v.name} 吗？`,
    detail: v.name.toLowerCase() === "path" ? "PATH 被删除后，命令行将找不到大部分开发工具。" : undefined,
    danger: true,
    confirmText: "删除",
  });
  if (!ok) return;
  try {
    toast(await api.setEnvVar(scope.value, v.name, ""), "ok");
    await load();
  } catch (e) {
    toastError(e);
  }
}

function addEntry() {
  const v = newEntry.value.trim();
  if (!v) return;
  if (pathDraft.value.some((p) => p.toLowerCase() === v.toLowerCase())) {
    toast("该目录已在 PATH 中", "warn");
    return;
  }
  pathDraft.value.push(v);
  newEntry.value = "";
}

function removeEntry(i: number) {
  pathDraft.value.splice(i, 1);
}

async function savePath() {
  if (saving.value) return;
  const ok = await confirmAction({
    title: "保存 PATH",
    message: `即将写入${scope.value === "user" ? "用户" : "系统"} PATH，共 ${pathDraft.value.length} 条。`,
    detail: scope.value === "system" && !snap.value?.isAdmin ? "系统级 PATH 需要管理员权限，当前可能会失败。" : "已打开的终端不会自动刷新，需要重开。",
  });
  if (!ok) return;
  saving.value = true;
  try {
    toast(await api.setPathEntries(scope.value, pathDraft.value), "ok");
    await load();
  } catch (e) {
    toastError(e);
  } finally {
    saving.value = false;
  }
}

onMounted(load);
</script>

<template>
  <div class="page">
    <div class="card">
      <div class="card-head">
        <div class="hstack wrap">
          <button class="chip" :class="{ active: scope === 'user' }" @click="setScope('user')">
            用户变量 · {{ snap?.user.length || 0 }}
          </button>
          <button class="chip" :class="{ active: scope === 'system' }" @click="setScope('system')">
            系统变量 · {{ snap?.system.length || 0 }}
          </button>
          <span v-if="scope === 'system' && !snap?.isAdmin" class="badge badge-warn">
            <AlertCircle :size="11" /> 修改需管理员权限
          </span>
        </div>
        <div class="hstack">
          <div class="search" style="width: 200px">
            <Pencil :size="13" style="opacity: 0" />
            <input v-model="search" class="input" style="padding-left: 11px" placeholder="筛选变量名或值" />
          </div>
          <button class="btn btn-sm" @click="openEnvPanel"><FolderCog :size="13" /> 系统面板</button>
          <button class="btn btn-sm" :disabled="loading" @click="load"><RefreshCw :size="13" :class="{ spin: loading }" /></button>
          <button class="btn btn-sm btn-primary" @click="openEdit()"><Plus :size="13" /> 新建变量</button>
        </div>
      </div>

      <div class="tbl-wrap" style="max-height: 380px">
        <table class="tbl">
          <thead>
            <tr>
              <th style="width: 240px">变量名</th>
              <th>值</th>
              <th style="width: 120px">类型</th>
              <th style="width: 90px"></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="v in filtered" :key="v.name">
              <td>
                <span class="cell-main mono">{{ v.name }}</span>
                <span v-if="v.name.toLowerCase() === 'path'" class="badge badge-info" style="margin-left: 6px">PATH</span>
              </td>
              <td class="mono ellipsis" style="max-width: 520px" :title="v.value">
                {{ v.name.toLowerCase() === "path" ? `${v.pathEntries.length} 个目录` : v.value || "（空）" }}
              </td>
              <td class="mute small">{{ v.valueType }}</td>
              <td>
                <div class="row-actions">
                  <button class="btn btn-sm btn-ghost" @click="openEdit(v)"><Pencil :size="12" /></button>
                  <button class="btn btn-sm btn-ghost" @click="removeVar(v)"><Trash2 :size="12" /></button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
        <div v-if="!filtered.length" class="empty">没有匹配的变量</div>
      </div>
    </div>

    <div class="card" id="path-editor">
      <div class="card-head">
        <div>
          <div class="card-title">PATH 逐条管理</div>
          <div class="card-desc">按目录逐行编辑，保存时自动去重；删除无效目录能减少命令解析报错</div>
        </div>
        <div class="hstack">
          <button class="btn btn-sm btn-ghost" :disabled="!pathDirty" @click="syncPathDraft">还原</button>
          <button class="btn btn-sm btn-primary" :disabled="!pathDirty || saving" @click="savePath">
            <Save :size="13" /> 保存 PATH
          </button>
        </div>
      </div>
      <div class="card-body">
        <div class="hstack" style="margin-bottom: 10px">
          <input
            v-model="newEntry"
            class="input"
            placeholder="新增目录，支持 %USERPROFILE% 等变量，回车添加"
            @keyup.enter="addEntry"
          />
          <button class="btn" @click="addEntry"><Plus :size="13" /> 添加</button>
        </div>
        <div class="plist">
          <div v-for="(p, i) in pathDraft" :key="p + i" class="plist-row">
            <span class="tag-soft">{{ i + 1 }}</span>
            <span class="mono grow ellipsis" :title="p">{{ p }}</span>
            <span
              class="badge"
              :class="
                pathVar?.pathEntries.find((e) => e.raw === p)?.exists === false
                  ? 'badge-err'
                  : pathDraft.filter((x) => x.toLowerCase() === p.toLowerCase()).length > 1
                    ? 'badge-warn'
                    : 'badge-ok'
              "
            >
              {{
                pathVar?.pathEntries.find((e) => e.raw === p)?.exists === false
                  ? "目录不存在"
                  : pathDraft.filter((x) => x.toLowerCase() === p.toLowerCase()).length > 1
                    ? "重复"
                    : "有效"
              }}
            </span>
            <button class="btn btn-sm btn-ghost" @click="removeEntry(i)"><X :size="12" /></button>
          </div>
        </div>
        <div v-if="!pathDraft.length" class="empty">当前 PATH 为空</div>
      </div>
    </div>

    <Transition name="fade">
      <div v-if="editOpen" class="mask" @click.self="editOpen = false">
        <div class="modal">
          <div class="modal-head">{{ editIsNew ? "新建环境变量" : `编辑 ${editName}` }}</div>
          <div class="modal-body vstack" style="gap: 12px">
            <div class="field">
              <label>变量名</label>
              <input v-model="editName" class="input mono" :disabled="!editIsNew" placeholder="例如 JAVA_HOME" />
            </div>
            <div class="field">
              <label>变量值</label>
              <textarea v-model="editValue" class="input" rows="3" placeholder="留空表示删除该变量" />
            </div>
            <div class="small mute">作用域：{{ scope === "user" ? "当前用户" : "系统（所有用户）" }}</div>
          </div>
          <div class="modal-foot">
            <button class="btn btn-ghost" @click="editOpen = false">取消</button>
            <button class="btn btn-primary" :disabled="saving" @click="saveVar">{{ saving ? "保存中…" : "保存" }}</button>
          </div>
        </div>
      </div>
    </Transition>
  </div>
</template>
