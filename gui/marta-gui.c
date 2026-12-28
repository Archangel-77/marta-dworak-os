#define _GNU_SOURCE
#include <gtk/gtk.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <unistd.h>
#include <fcntl.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>

static const char *DEDICATION =
    "Thank you for showing me how to walk again, on the path to the mountain...";

static GtkWidget *window_widget;
static GtkWidget *history_view;
static GtkWidget *entry_widget;
static GtkWidget *send_button;
static GtkTextBuffer *history_buffer;

static void append_history(const char *prefix, const char *text) {
    GtkTextIter end;
    gtk_text_buffer_get_end_iter(history_buffer, &end);
    char *line = g_strdup_printf("%s%s\n\n", prefix, text ? text : "");
    gtk_text_buffer_insert(history_buffer, &end, line, -1);
    g_free(line);
    gtk_text_buffer_get_end_iter(history_buffer, &end);
    GtkTextMark *mark = gtk_text_buffer_get_mark(history_buffer, "end");
    if (!mark) {
        gtk_text_buffer_create_mark(history_buffer, "end", &end, FALSE);
        mark = gtk_text_buffer_get_mark(history_buffer, "end");
    } else {
        gtk_text_buffer_move_mark(history_buffer, mark, &end);
    }
    gtk_text_view_scroll_mark_onscreen(GTK_TEXT_VIEW(history_view), mark);
}

static char *msg_response = NULL;

static gboolean show_response(gpointer data) {
    (void)data;
    append_history("Marta: ", msg_response ? msg_response : "(no reply)");
    g_free(msg_response);
    msg_response = NULL;
    gtk_widget_set_sensitive(send_button, TRUE);
    gtk_widget_grab_focus(entry_widget);
    return G_SOURCE_REMOVE;
}

static char *json_escape(const char *s) {
    GString *out = g_string_new(NULL);
    for (const char *p = s; p && *p; ++p) {
        switch (*p) {
            case '"': g_string_append(out, "\\\""); break;
            case '\\': g_string_append(out, "\\\\"); break;
            case '\n': g_string_append(out, "\\n"); break;
            case '\r': g_string_append(out, "\\r"); break;
            case '\t': g_string_append(out, "\\t"); break;
            default:
                if ((unsigned char)*p < 0x20)
                    g_string_append_printf(out, "\\u%04x", (unsigned char)*p);
                else
                    g_string_append_c(out, *p);
        }
    }
    return g_string_free(out, FALSE);
}

static char *parse_message(const char *json) {
    const char *key = "\"message\":\"";
    const char *p = strstr(json, key);
    if (!p) return g_strdup(json && *json ? json : "No reply from Marta.");
    p += strlen(key);
    GString *out = g_string_new(NULL);
    while (*p && *p != '"') {
        if (*p == '\\' && p[1]) {
            p++;
            switch (*p) {
                case 'n': g_string_append_c(out, '\n'); break;
                case 'r': g_string_append_c(out, '\r'); break;
                case 't': g_string_append_c(out, '\t'); break;
                case 'u': {
                    char hex[5] = {0};
                    for (int i = 0; i < 4 && p[1 + i]; ++i) hex[i] = p[1 + i];
                    gunichar ch = (gunichar)strtoul(hex, NULL, 16);
                    if (ch) g_string_append_unichar(out, ch);
                    p += strlen(hex);
                    break;
                }
                default: g_string_append_c(out, *p); break;
            }
        } else {
            g_string_append_c(out, *p);
        }
        p++;
    }
    return g_string_free(out, FALSE);
}

static void socket_path(char *buf, size_t len) {
    const char *sock = getenv("MARTA_SOCKET");
    if (sock && *sock) {
        g_strlcpy(buf, sock, len);
        return;
    }
    const char *root = getenv("MARTA_ROOT");
    if (!root || !*root) root = "/var/lib/marta";
    if (strcmp(root, "/var/lib/marta") == 0)
        g_strlcpy(buf, "/run/marta.sock", len);
    else
        g_snprintf(buf, len, "%s/marta.sock", root);
}

static void build_request(char *req, size_t cap, const char *utterance) {
    char *esc = json_escape(utterance);
    const char *p = getenv("MARTA_USER");
    char *person = p && *p ? json_escape(p) : NULL;
    if (person)
        g_snprintf(req, cap, "{\"kind\":\"utterance\",\"utterance\":\"%s\",\"person\":\"%s\"}\n", esc, person);
    else
        g_snprintf(req, cap, "{\"kind\":\"utterance\",\"utterance\":\"%s\",\"person\":null}\n", esc);
    g_free(esc);
    g_free(person);
}

static int connect_daemon(void) {
    char path[512];
    socket_path(path, sizeof(path));
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    g_strlcpy(addr.sun_path, path, sizeof(addr.sun_path));
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        close(fd);
        return -1;
    }
    return fd;
}

static int write_all(int fd, const char *buf, size_t len) {
    size_t done = 0;
    while (done < len) {
        ssize_t n = write(fd, buf + done, len - done);
        if (n <= 0) return -1;
        done += (size_t)n;
    }
    return 0;
}

static int exchange(const char *utterance, char *reply, size_t reply_cap) {
    int fd = connect_daemon();
    if (fd < 0) return -1;
    char req[8192];
    build_request(req, sizeof(req), utterance);
    if (write_all(fd, req, strlen(req)) != 0) {
        close(fd);
        return -2;
    }
    ssize_t n = read(fd, reply, reply_cap - 1);
    close(fd);
    if (n <= 0) return -2;
    reply[n] = '\0';
    return 0;
}

static void local_queue_path(char *buf, size_t len) {
    const char *state = getenv("XDG_STATE_HOME");
    if (state && *state) {
        g_snprintf(buf, len, "%s/marta/queue.jsonl", state);
        return;
    }
    const char *home = getenv("HOME");
    if (!home || !*home) home = "/tmp";
    g_snprintf(buf, len, "%s/.local/state/marta/queue.jsonl", home);
}

static void append_local_queue(const char *utterance) {
    char path[1024];
    local_queue_path(path, sizeof(path));
    char *dir = g_path_get_dirname(path);
    if (g_mkdir_with_parents(dir, 0700) != 0) {
        g_free(dir);
        return;
    }
    g_free(dir);
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND, 0600);
    if (fd < 0) return;
    size_t len = strlen(utterance);
    (void)write_all(fd, utterance, len);
    (void)write_all(fd, "\n", 1);
    close(fd);
}

static void flush_local_queue(void) {
    char path[1024];
    local_queue_path(path, sizeof(path));
    gchar *contents = NULL;
    gsize length = 0;
    if (!g_file_get_contents(path, &contents, &length, NULL)) return;
    (void)length;
    gchar **lines = g_strsplit(contents, "\n", -1);
    GString *remaining = g_string_new(NULL);
    for (int i = 0; lines && lines[i]; ++i) {
        g_strstrip(lines[i]);
        if (!*lines[i]) continue;
        char reply[16384];
        if (exchange(lines[i], reply, sizeof(reply)) != 0) {
            g_string_append(remaining, lines[i]);
            g_string_append_c(remaining, '\n');
        }
    }
    if (remaining->len == 0) {
        unlink(path);
    } else {
        g_file_set_contents(path, remaining->str, (gssize)remaining->len, NULL);
        chmod(path, 0600);
    }
    g_string_free(remaining, TRUE);
    g_strfreev(lines);
    g_free(contents);
}

static gpointer worker(gpointer data) {
    const char *utterance = (const char *)data;
    flush_local_queue();
    char reply[16384];
    int rc = exchange(utterance, reply, sizeof(reply));
    if (rc == 0) {
        msg_response = parse_message(reply);
    } else if (rc == -1) {
        append_local_queue(utterance);
        msg_response = g_strdup("The daemon is away - I queued that for when it returns.");
    } else {
        msg_response = g_strdup("No reply from Marta (is the daemon running?).");
    }
    g_idle_add(show_response, NULL);
    g_free(data);
    return NULL;
}

static void send_utterance(GtkWidget *widget, gpointer data) {
    (void)widget; (void)data;
    const char *raw = gtk_editable_get_text(GTK_EDITABLE(entry_widget));
    char *copy = g_strdup(raw ? raw : "");
    g_strstrip(copy);
    if (!*copy) { g_free(copy); return; }
    append_history("You: ", copy);
    gtk_editable_set_text(GTK_EDITABLE(entry_widget), "");
    gtk_widget_set_sensitive(send_button, FALSE);
    g_thread_unref(g_thread_new("marta-ipc", worker, copy));
}

static void close_persona(GtkWidget *widget, gpointer data) {
    (void)widget;
    gtk_window_destroy(GTK_WINDOW(data));
}

static void show_persona(GtkWidget *widget, gpointer data) {
    (void)widget;
    GtkApplication *app = GTK_APPLICATION(data);
    const char *path = getenv("MARTA_PERSONA");
    if (!path || !*path) path = "/usr/share/marta/PERSONA.md";

    char *text = NULL;
    if (!g_file_get_contents(path, &text, NULL, NULL) || !text) {
        text = g_strdup("The persona file is not installed yet.\n\nExpected at /usr/share/marta/PERSONA.md\n\nRun `marta persona` from the terminal.");
    }

    GtkWidget *dialog = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(dialog), "Marta Dworak — Persona");
    gtk_window_set_transient_for(GTK_WINDOW(dialog), GTK_WINDOW(window_widget));
    gtk_window_set_modal(GTK_WINDOW(dialog), TRUE);
    gtk_window_set_default_size(GTK_WINDOW(dialog), 820, 720);

    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 12);
    gtk_widget_add_css_class(box, "persona-dialog");
    gtk_widget_set_margin_top(box, 24);
    gtk_widget_set_margin_bottom(box, 24);
    gtk_widget_set_margin_start(box, 28);
    gtk_widget_set_margin_end(box, 28);

    GtkWidget *heading = gtk_label_new("MARTA DWORAK — PERSONA");
    gtk_widget_add_css_class(heading, "persona-title");
    gtk_box_append(GTK_BOX(box), heading);

    GtkWidget *scrolled = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(scrolled, TRUE);
    gtk_widget_add_css_class(scrolled, "history");
    GtkWidget *view = gtk_text_view_new();
    gtk_text_view_set_editable(GTK_TEXT_VIEW(view), FALSE);
    gtk_text_view_set_cursor_visible(GTK_TEXT_VIEW(view), FALSE);
    gtk_text_view_set_wrap_mode(GTK_TEXT_VIEW(view), GTK_WRAP_WORD_CHAR);
    gtk_widget_set_margin_top(view, 16);
    gtk_widget_set_margin_bottom(view, 16);
    gtk_widget_set_margin_start(view, 18);
    gtk_widget_set_margin_end(view, 18);
    gtk_widget_add_css_class(view, "persona-text");
    GtkTextBuffer *buf = gtk_text_view_get_buffer(GTK_TEXT_VIEW(view));
    gtk_text_buffer_set_text(buf, text, -1);
    g_free(text);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scrolled), view);
    gtk_box_append(GTK_BOX(box), scrolled);

    GtkWidget *close = gtk_button_new_with_label("Close");
    gtk_widget_set_halign(close, GTK_ALIGN_END);
    gtk_widget_add_css_class(close, "send");
    g_signal_connect(close, "clicked", G_CALLBACK(close_persona), dialog);
    gtk_box_append(GTK_BOX(box), close);

    gtk_window_set_child(GTK_WINDOW(dialog), box);
    gtk_window_present(GTK_WINDOW(dialog));
}

static void activate(GtkApplication *app, gpointer user_data) {
    (void)user_data;
    window_widget = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(window_widget), "Marta Dworak");
    gtk_window_set_default_size(GTK_WINDOW(window_widget), 1280, 800);
    gtk_window_fullscreen(GTK_WINDOW(window_widget));

    GtkWidget *root = gtk_box_new(GTK_ORIENTATION_VERTICAL, 14);
    gtk_widget_add_css_class(root, "root");
    gtk_widget_set_margin_top(root, 26);
    gtk_widget_set_margin_bottom(root, 22);
    gtk_widget_set_margin_start(root, 36);
    gtk_widget_set_margin_end(root, 36);
    gtk_window_set_child(GTK_WINDOW(window_widget), root);

    GtkWidget *title = gtk_label_new("MARTA DWORAK");
    gtk_widget_add_css_class(title, "title");
    gtk_box_append(GTK_BOX(root), title);

    GtkWidget *ded = gtk_label_new(DEDICATION);
    gtk_label_set_wrap(GTK_LABEL(ded), TRUE);
    gtk_label_set_justify(GTK_LABEL(ded), GTK_JUSTIFY_CENTER);
    gtk_widget_add_css_class(ded, "dedication");
    gtk_box_append(GTK_BOX(root), ded);

    GtkWidget *scrolled = gtk_scrolled_window_new();
    gtk_widget_set_vexpand(scrolled, TRUE);
    gtk_widget_add_css_class(scrolled, "history");
    history_view = gtk_text_view_new();
    gtk_text_view_set_editable(GTK_TEXT_VIEW(history_view), FALSE);
    gtk_text_view_set_cursor_visible(GTK_TEXT_VIEW(history_view), FALSE);
    gtk_text_view_set_wrap_mode(GTK_TEXT_VIEW(history_view), GTK_WRAP_WORD_CHAR);
    gtk_widget_set_margin_top(history_view, 16);
    gtk_widget_set_margin_bottom(history_view, 16);
    gtk_widget_set_margin_start(history_view, 18);
    gtk_widget_set_margin_end(history_view, 18);
    gtk_widget_add_css_class(history_view, "history-text");
    history_buffer = gtk_text_view_get_buffer(GTK_TEXT_VIEW(history_view));
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scrolled), history_view);
    gtk_box_append(GTK_BOX(root), scrolled);

    GtkWidget *row = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 10);
    entry_widget = gtk_entry_new();
    gtk_widget_set_hexpand(entry_widget, TRUE);
    gtk_entry_set_placeholder_text(GTK_ENTRY(entry_widget), "Speak to Marta...");
    gtk_widget_add_css_class(entry_widget, "entry");
    g_signal_connect(entry_widget, "activate", G_CALLBACK(send_utterance), NULL);
    gtk_box_append(GTK_BOX(row), entry_widget);
    GtkWidget *persona_button = gtk_button_new_with_label("Persona");
    gtk_widget_add_css_class(persona_button, "persona");
    g_signal_connect(persona_button, "clicked", G_CALLBACK(show_persona), app);
    gtk_box_append(GTK_BOX(row), persona_button);
    send_button = gtk_button_new_with_label("Send");
    gtk_widget_add_css_class(send_button, "send");
    g_signal_connect(send_button, "clicked", G_CALLBACK(send_utterance), NULL);
    gtk_box_append(GTK_BOX(row), send_button);
    gtk_box_append(GTK_BOX(root), row);

    GtkWidget *odra = gtk_label_new("For the Odra — because a river is a person too.");
    gtk_widget_add_css_class(odra, "odra");
    gtk_box_append(GTK_BOX(root), odra);

    GtkCssProvider *css = gtk_css_provider_new();
    gtk_css_provider_load_from_string(css,
        "window, .root { background-color: #050505; color: #f6e7e9; }"
        ".title { font-size: 30px; font-weight: 800; letter-spacing: 7px; color: #d21f2f; }"
        ".dedication { font-size: 15px; font-style: italic; color: #e7c3c8; }"
        ".history { background-color: #0d0809; border: 1px solid #4a1117; border-radius: 16px; }"
        ".history-text { background-color: transparent; color: #f4dfe2; font-size: 15px; }"
        "textview, text { background-color: transparent; color: #f4dfe2; }"
        ".entry { background-color: #120b0c; color: #ffffff; border: 1px solid #7d1620; border-radius: 10px; padding: 10px; font-size: 15px; }"
        ".entry:focus { border-color: #e22838; }"
        ".send { background-color: #931522; color: #ffffff; border: none; border-radius: 10px; padding: 10px 20px; font-weight: 700; }"
        ".send:hover { background-color: #c21a2b; }"
        ".send:disabled { background-color: #3d0c12; color: #a98b8f; }"
        ".odra { font-size: 12px; letter-spacing: 1px; color: #9fb6c9; }"
        ".persona { background-color: #120b0c; color: #9fb6c9; border: 1px solid #2b3d4a; border-radius: 10px; padding: 10px 16px; }"
        ".persona:hover { background-color: #182530; }"
        ".persona-dialog { background-color: #050505; }"
        ".persona-title { font-size: 22px; font-weight: 700; letter-spacing: 3px; color: #d21f2f; }"
        ".persona-text { background-color: transparent; color: #f4dfe2; font-size: 14px; }"
    );
    gtk_style_context_add_provider_for_display(
        gdk_display_get_default(), GTK_STYLE_PROVIDER(css),
        GTK_STYLE_PROVIDER_PRIORITY_APPLICATION);
    g_object_unref(css);

    append_history("", "Marta is here. Say what you need.");
    gtk_window_present(GTK_WINDOW(window_widget));
    gtk_widget_grab_focus(entry_widget);
}

int main(int argc, char **argv) {
    GtkApplication *app = gtk_application_new("org.marta.Dworak", G_APPLICATION_DEFAULT_FLAGS);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    g_object_unref(app);
    return status;
}
