import { reactive } from "vue";

export interface ConfirmOptions {
  title?: string;
  message: string;
  detail?: string;
  confirmText?: string;
  cancelText?: string;
  danger?: boolean;
}

type Pending = {
  opts: ConfirmOptions;
  resolve: (v: boolean) => void;
};

export const confirmState = reactive({
  open: false,
  opts: { message: "" } as ConfirmOptions,
});

const queue: Pending[] = [];
let current: Pending | null = null;

function showNext() {
  if (current) return;
  const next = queue.shift();
  if (!next) {
    confirmState.open = false;
    return;
  }
  current = next;
  confirmState.opts = next.opts;
  confirmState.open = true;
}

/** 并发调用会排队，前一个弹窗结算后才展示下一个，避免 resolve 被覆盖导致 Promise 永久悬挂 */
export function confirmAction(opts: ConfirmOptions): Promise<boolean> {
  return new Promise((resolve) => {
    queue.push({ opts, resolve });
    showNext();
  });
}

export function settleConfirm(value: boolean) {
  if (!current) return;
  const req = current;
  current = null;
  confirmState.open = false;
  req.resolve(value);
  // 等当前弹窗完成隐藏过渡，再展示队列中的下一个
  window.setTimeout(showNext, 0);
}
