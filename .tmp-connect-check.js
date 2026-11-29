
      (() => {
        const token = new URLSearchParams(location.search).get("t") || "";

        const $ = (id) => document.getElementById(id);
        const form = $("dav-form");
        const alertBox = $("alert");
        const submit = $("submit");
        const submitLabel = $("submit-label");
        const spinner = $("spinner");
        const cancel = $("cancel");
        const password = $("password");
        const toggle = $("toggle-password");

        let busy = false;

        function setBusy(next) {
          busy = next;
          submit.disabled = next;
          cancel.disabled = next;
          spinner.hidden = !next;
          submitLabel.textContent = next ? "正在连接…" : "测试并连接";
          form.setAttribute("aria-busy", String(next));
        }

        function showError(message) {
          alertBox.textContent = message;
          alertBox.hidden = false;
          alertBox.classList.remove("is-in");
          // 下一帧再挂类，让入场动画每次都重放。
          requestAnimationFrame(() => alertBox.classList.add("is-in"));
        }

        function clearError() {
          alertBox.hidden = true;
          alertBox.textContent = "";
        }

        function fieldValue(id) {
          return $(id).value.trim();
        }

        toggle.addEventListener("click", () => {
          const shown = password.type === "text";
          password.type = shown ? "password" : "text";
          toggle.setAttribute("aria-pressed", String(!shown));
          toggle.setAttribute("aria-label", shown ? "显示密码" : "隐藏密码");
          password.focus({ preventScroll: true });
        });

        async function post(path, body) {
          const response = await fetch(path, {
            method: "POST",
            headers: {
              "Content-Type": "application/json",
              "X-FMP-Token": token,
            },
            body: JSON.stringify(body || {}),
          });
          let data = {};
          try {
            data = await response.json();
          } catch (_) {
            /* 服务端没按约定回 JSON，下面用状态码兜底。 */
          }
          return { response, data };
        }

        function showDone(data) {
          $("done-name").textContent = data.name || "WebDAV";
          $("done-url").textContent = data.url || "";
          $("card-form").hidden = true;
          $("card-done").hidden = false;
          document.title = "已连接 · FireflyMusic";
          $("done-close").focus({ preventScroll: true });
        }

        form.addEventListener("submit", async (event) => {
          event.preventDefault();
          if (busy) return;
          clearError();

          const url = fieldValue("url");
          if (!/^https?:\/\/\S+$/i.test(url)) {
            showError("服务器地址要以 http:// 或 https:// 开头。");
            $("url").focus();
            return;
          }

          setBusy(true);
          try {
            const { response, data } = await post("/api/connect", {
              url,
              username: fieldValue("username"),
              password: $("password").value,
              name: fieldValue("name"),
            });

            if (!response.ok || !data.ok) {
              const reason =
                data.message ||
                (response.status === 403
                  ? "这次连接已经失效，请回到 FireflyMusic 重新点一次 WebDAV。"
                  : `连接失败（HTTP ${response.status}）。`);
              showError(reason);
              return;
            }

            showDone(data);
          } catch (_) {
            showError("连不上本机服务，FireflyMusic 可能已经关闭了。");
          } finally {
            setBusy(false);
          }
        });

        async function bail() {
          try {
            await post("/api/cancel", {});
          } catch (_) {
            /* 服务已经关了也不用管。 */
          }
          closePage();
        }

        function closePage() {
          window.close();
          // 脚本没权限关窗口时（比如直接输地址打开），给一句提示。
          setTimeout(() => {
            if (document.hidden) return;
            $("done-hint").hidden = false;
            $("form-hint").hidden = false;
          }, 350);
        }

        cancel.addEventListener("click", bail);
        $("done-close").addEventListener("click", closePage);

        document.addEventListener("keydown", (event) => {
          if (event.key === "Escape" && !busy) {
            event.preventDefault();
            bail();
          }
        });
      })();
    