// LiteDesk: escritorio Win32 de LightDesktop. Modo 0 para la vista previa, 1 para el shell.
#define NOMINMAX
#include <windows.h>
#include <shlobj.h>
#include <commctrl.h>
#include <gdiplus.h>
#include <algorithm>
#include <vector>
#include <string>
#include <cmath>
using namespace Gdiplus;
using namespace std;
using S = wstring;
struct Item {
    S name, path;
    bool dir = false;
};
struct Hit {
    RECT r;
    int id;
};
extern "C" unsigned lite_ready();
extern "C" void lite_confirm_update();
extern "C" void lite_emergency();
extern "C" int lite_restore();
bool nativeShell = false;
HWND win, query, items;
DWORD WINAPI rescue(void *ready) {
    if (!RegisterHotKey(nullptr, 3, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 'E'))
        return 1;
    SetEvent((HANDLE)ready);
    MSG msg;
    while (GetMessage(&msg, nullptr, 0, 0) > 0)
        if (msg.message == WM_HOTKEY)
            lite_emergency();
    return 0;
}
HFONT font;
int W = 640, H = 460, theme = 0, page = 0, hot = 0, limit = 0;
float scale = 1;
int dpi() {
    HDC d = GetDC(nullptr);
    int n = GetDeviceCaps(d, LOGPIXELSX);
    ReleaseDC(nullptr, d);
    return n;
}
HBRUSH panel;
HBITMAP bg;
vector<Hit> hits;
vector<HWND> tasks;
vector<Item> apps, files, rows;
S cwd;
bool indexed = false, refreshing = false;
const int ink = 0x101929, white = 0xf8f7f4;
int accent() { return theme == 1 ? 0x80e6cb : 0xffbb88; }
Color col(int c) { return Color(0xff000000u | c); }
void box(Graphics &g, int x, int y, int w, int h, int c, int r = 0) {
    SolidBrush b(col(c));
    if (!r) {
        g.FillRectangle(&b, x, y, w, h);
        return;
    }
    GraphicsPath p;
    int d = r * 2;
    p.AddArc(x, y, d, d, 180, 90);
    p.AddArc(x + w - d, y, d, d, 270, 90);
    p.AddArc(x + w - d, y + h - d, d, d, 0, 90);
    p.AddArc(x, y + h - d, d, d, 90, 90);
    p.CloseFigure();
    g.FillPath(&b, &p);
}
void label(Graphics &g, S s, int x, int y, int w, int h, int size, int c = white, bool center = false,
           const wchar_t *face = L"Segoe UI") {
    Font f(face, (REAL)size, FontStyleRegular, UnitPixel);
    SolidBrush b(col(c));
    StringFormat fmt;
    fmt.SetLineAlignment(StringAlignmentCenter);
    fmt.SetAlignment(center ? StringAlignmentCenter : StringAlignmentNear);
    fmt.SetFormatFlags(StringFormatFlagsNoWrap);
    fmt.SetTrimming(StringTrimmingEllipsisCharacter);
    g.DrawString(s.c_str(), -1, &f, RectF((REAL)x, (REAL)y, (REAL)w, (REAL)h), &fmt, &b);
}
void landscape(Graphics &g) {
    if (theme == 2) {
        g.Clear(col(0x192436));
        return;
    }
    int colors[][7] = {{0x182849, 0xbc7780, 0xffb77c, 0x995d71, 0x603f60, 0x302e50, 0x141e33},
                       {0x10243d, 0x357580, 0xf1d59e, 0x50858a, 0x2f606c, 0x1d4054, 0x102338}};
    auto c = colors[theme];
    int horizon = H * 60 / 100;
    for (int y = 0; y < horizon; y++) {
        double t = 2. * y / horizon;
        int a = int(t);
        t -= a;
        int rgb = 0;
        for (int j : {0, 8, 16})
            rgb |= int(((c[a] >> j) & 255) * (1 - t) + ((c[a + 1] >> j) & 255) * t) << j;
        box(g, 0, y, W, 1, rgb);
    }
    box(g, 0, horizon, W, H - horizon, c[2]);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    SolidBrush sun(col(0xffe6af));
    int R = H / 13;
    g.FillEllipse(&sun, W * 68 / 100 - R, H * 52 / 100 - R, 2 * R, 2 * R);
    unsigned seed = 342;
    auto rnd = [&]() {
        seed = 1664525 * seed + 1013904223;
        return (seed >> 8) / 16777216.;
    };
    for (int i = 0; i < 75; i++) {
        SolidBrush b(Color(140, 255, 246, 223));
        g.FillEllipse(&b, int(rnd() * W), int(rnd() * H * .32), 2, 2);
    }
    Pen bird(col(0x412e45), 1.6f);
    for (int i = 0; i < 6; i++) {
        int x = int(W * (.73 + .13 * rnd())), y = int(H * (.34 + .1 * rnd())), r = 3 + int(6 * rnd());
        g.DrawBezier(&bird, x - r, y - 2, x - 2, y - 2, x - 1, y, x, y + 2);
        g.DrawBezier(&bird, x, y + 2, x + 1, y - 1, x + 3, y - 4, x + r, y - 4);
    }
    for (int k = 0; k < 4; k++) {
        vector<Point> pts = {{0, H}};
        SolidBrush b(col(c[3 + k]));
        double jitter = 0;
        for (int x = 0; x <= W + 6; x += 6) {
            double u = double(x) / W;
            jitter = jitter * .85 + (rnd() - .5) * .014;
            int y = int(H * (.57 + .096 * k - .22 * abs(u - .55) + .053 * sin(10 * u + 3 * k) + .024 * cos(23 * u + k) +
                             .011 * sin(54 * u) + jitter));
            pts.emplace_back(x, y);
            if (k >= 2) {
                int h = int(H * (.012 + .048 * rnd()) * (k == 3 ? 1 + 5 * pow(abs(2 * u - 1), 5) : .5));
                for (int j = 0; j < 5; j++) {
                    int d = 2 + h * (j + 1) / 32, t = y - h + j * h / 6;
                    Point a[] = {{x, t}, {x - d, t + h / 2}, {x + d, t + h / 2}};
                    g.FillPolygon(&b, a, 3);
                }
            }
        }
        pts.emplace_back(W, H);
        g.FillPolygon(&b, pts.data(), (int)pts.size());
    }
}
void paint(HDC dc) {
    Graphics g(dc);
    g.ScaleTransform(scale, scale);
    g.SetTextRenderingHint(TextRenderingHintClearTypeGridFit);
    g.SetSmoothingMode(SmoothingModeAntiAlias);
    hits.clear();
    auto button = [&](int id, int x, int y, int w, int h, S name, int fill = ink, int fg = white, bool icon = false) {
        hits.push_back({{x, y, x + w, y + h}, id});
        if (hot == id) {
            fill = white;
            fg = ink;
        }
        box(g, x, y, w, h, fill, 9);
        label(g, name, x + 3, y, w - 6, h, icon ? 20 : 14, fg, true, icon ? L"Segoe MDL2 Assets" : L"Segoe UI");
    };
    SYSTEMTIME st;
    GetLocalTime(&st);
    wchar_t clock[16], date[100];
    swprintf_s(clock, L"%02d:%02d", st.wHour, st.wMinute);
    GetDateFormatW(0x0c0a, 0, &st, L"dddd, d 'de' MMMM", date, 100);
    int bar = H - 64;
    if (!page) {
        label(g,
              nativeShell ? L"LightDesktop    /    Ultra Low end    ·    Experimental"
                          : L"Ultra Low end    ·    Vista previa    /    F2 cambia el fondo",
              0, bar - 50, W, 36, 15, white, true);
        int fs = min(92, H / 7);
        label(g, clock, 0, H / 10, W, fs + 16, fs, white, true, L"Segoe UI Light");
        label(g, date, 0, H / 10 + fs + 10, W, 32, 19, white, true);
        const wchar_t *names[] = {L"Archivos", L"Descargas", L"Documentos", L"Papelera"};
        const wchar_t *icons[] = {L"\ue8da", L"\ue896", L"\ue8a5", L"\ue74d"};
        for (int i = 0; i < 4; i++) {
            int y = 24 + i * min(96, (bar - 28) / 4);
            button(10 + i, 36, y, 50, 46, icons[i], ink, accent(), true);
            label(g, names[i], 2, y + 46, 120, 24, 14, white, true);
        }
    } else {
        int w = min(580, W - 32);
        box(g, 16, 14, w, bar - 24, 0x182438, 16);
        button(6, 30, 26, 38, 36, page == 1 ? L"\ue71d" : L"\ue70e", ink, accent(), true);
        label(g, page == 1 ? L"Aplicaciones" : cwd, 80, 24, w - 128, 40, 16);
        button(7, w - 36, 26, 38, 36, L"\ue711", ink, white, true);
        if (!rows.size())
            label(g, L"Sin resultados", 40, 120, w - 60, 40, 16);
    }
    box(g, 0, bar, W, 64, ink);
    button(1, 14, bar + 11, 90, 42, L"LiteDesk", accent(), ink);
    button(2, 112, bar + 11, 44, 42, L"\ue8da", 0x23334b, white, true);
    int n = min((int)tasks.size(), max(0, (W - 380) / 76));
    int width = min(165, (W - 380) / max(1, n));
    for (int i = 0; i < n; i++) {
        wchar_t title[160] = {};
        GetWindowTextW(tasks[i], title, 160);
        button(100 + i, 166 + i * width, bar + 11, width - 6, 42, title, 0x23334b);
    }
    button(3, W - 210, bar + 11, 42, 42, L"\ue790", ink, accent(), true);
    button(4, W - 164, bar + 11, 42, 42, nativeShell ? L"\ue721" : L"\ue921", ink, white, true);
    button(5, W - 118, bar + 11, 42, 42, L"\ue711", ink, white, true);
    label(g, clock, W - 76, bar, 72, 64, 16, white, true);
}
S known(REFKNOWNFOLDERID id) {
    PWSTR p = nullptr;
    S s;
    if (SUCCEEDED(SHGetKnownFolderPath(id, 0, nullptr, &p)))
        s = p;
    CoTaskMemFree(p);
    return s;
}
S join(S p, S n) { return p + (p.back() == L'\\' ? L"" : L"\\") + n; }
void scan(S p, bool menu, int depth = 0) {
    if (p.empty() || depth > 12)
        return;
    WIN32_FIND_DATA d;
    HANDLE f = FindFirstFileW(join(p, L"*").c_str(), &d);
    if (f == INVALID_HANDLE_VALUE) {
        if (!menu && GetLastError() != ERROR_FILE_NOT_FOUND)
            MessageBoxW(win, L"No se pudo leer esta carpeta.", L"LiteDesk", MB_OK);
        return;
    }
    do {
        S n = d.cFileName;
        if (n == L"." || n == L".." || (d.dwFileAttributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)))
            continue;
        S path = join(p, n);
        bool dir = (d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
        if (!menu)
            files.push_back({n, path, dir});
        else if (dir) {
            if (!(d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT))
                scan(path, true, depth + 1);
        } else if (n.size() > 4 && !_wcsicmp(n.c_str() + n.size() - 4, L".lnk"))
            apps.push_back({n.substr(0, n.size() - 4), path});
    } while (FindNextFileW(f, &d));
    FindClose(f);
}
void filter() {
    wchar_t q[256];
    GetWindowTextW(query, q, 256);
    rows.clear();
    SendMessage(items, WM_SETREDRAW, FALSE, 0);
    SendMessage(items, LB_RESETCONTENT, 0, 0);
    for (auto &a : page == 1 ? apps : files) {
        if (*q && FindNLSStringEx(LOCALE_NAME_USER_DEFAULT, FIND_FROMSTART | NORM_IGNORECASE, a.name.c_str(), -1, q, -1,
                                  nullptr, nullptr, nullptr, 0) < 0)
            continue;
        rows.push_back(a);
        S s = (a.dir ? L"  [ + ]   " : L"          ") + a.name;
        SendMessage(items, LB_ADDSTRING, 0, (LPARAM)s.c_str());
    }
    SendMessage(items, LB_SETCURSEL, 0, 0);
    SendMessage(items, WM_SETREDRAW, TRUE, 0);
    InvalidateRect(items, nullptr, TRUE);
    InvalidateRect(win, nullptr, FALSE);
}
void layout() {
    int w = min(580, W - 32) - 32;
    MoveWindow(query, int(32 * scale), int(72 * scale), int(w * scale), int(32 * scale), TRUE);
    MoveWindow(items, int(32 * scale), int(115 * scale), int(w * scale), int((H - 207) * scale), TRUE);
}
void show(int mode, S p = L"") {
    page = mode;
    cwd = p;
    refreshing = true;
    if (page == 1 && !indexed) {
        wchar_t sys[MAX_PATH] = {};
        GetSystemDirectoryW(sys, MAX_PATH);
        apps = {{L"Bloc de notas", join(sys, L"notepad.exe")},
                {L"Calculadora", join(sys, L"calc.exe")},
                {L"Configuración", L"ms-settings:"},
                {L"Todas las aplicaciones", L"shell:AppsFolder"}};
        scan(known(FOLDERID_Programs), true);
        scan(known(FOLDERID_CommonPrograms), true);
        indexed = true;
    } else if (page == 2) {
        files.clear();
        scan(cwd, false);
    }
    if (page) {
        auto &v = page == 1 ? apps : files;
        sort(v.begin(), v.end(), [](auto &a, auto &b) {
            return a.dir != b.dir ? a.dir > b.dir : _wcsicmp(a.name.c_str(), b.name.c_str()) < 0;
        });
        SetWindowTextW(query, L"");
        SendMessage(query, EM_SETCUEBANNER, TRUE, (LPARAM)L"Buscar...");
        filter();
        layout();
    }
    refreshing = false;
    ShowWindow(query, page ? SW_SHOW : SW_HIDE);
    ShowWindow(items, page ? SW_SHOW : SW_HIDE);
    SetFocus(page ? query : win);
    InvalidateRect(win, nullptr, FALSE);
}
void launch(S p) {
    show(0);
    if ((INT_PTR)ShellExecuteW(win, L"open", p.c_str(), nullptr, nullptr, SW_SHOWNORMAL) <= 32)
        MessageBoxW(win, L"No se pudo abrir el elemento.", L"LiteDesk", 0);
}
void choose() {
    int i = (int)SendMessage(items, LB_GETCURSEL, 0, 0);
    if (i < 0 || i >= (int)rows.size())
        return;
    Item a = rows[i];
    if (a.dir)
        show(2, a.path);
    else
        launch(a.path);
}
void act(int id) {
    if (id == 1)
        show(page == 1 ? 0 : 1);
    if (id == 2 || id == 10)
        show(2, known(FOLDERID_Profile));
    if (id == 11)
        show(2, known(FOLDERID_Downloads));
    if (id == 12)
        show(2, known(FOLDERID_Documents));
    if (id == 13)
        launch(L"shell:RecycleBinFolder");
    if (id == 3) {
        theme = (theme + 1) % 3;
        if (bg)
            DeleteObject(bg);
        bg = nullptr;
        InvalidateRect(win, nullptr, FALSE);
    }
    if (id == 4) {
        if (nativeShell)
            show(1);
        else
            ShowWindow(win, SW_MINIMIZE);
    }
    if (id == 5)
        PostMessage(win, WM_CLOSE, 0, 0);
    if (id == 7)
        show(0);
    if (id == 6) {
        if (page == 1)
            launch(L"shell:AppsFolder");
        else if (cwd.size() <= 3)
            show(0);
        else {
            S p = cwd.substr(0, cwd.find_last_of(L'\\'));
            if (p.size() == 2)
                p += L"\\";
            show(2, p);
        }
    }
    if (id >= 100 && id - 100 < (int)tasks.size()) {
        HWND t = tasks[id - 100];
        if (IsIconic(t))
            ShowWindowAsync(t, SW_RESTORE);
        SetForegroundWindow(t);
    }
}
void updateTasks() {
    tasks.clear();
    EnumWindows(
        [](HWND t, LPARAM) -> BOOL {
            if (t != win && t != GetShellWindow() && IsWindowVisible(t) && !GetWindow(t, GW_OWNER) &&
                !(GetWindowLong(t, GWL_EXSTYLE) & WS_EX_TOOLWINDOW) && GetWindowTextLength(t))
                tasks.push_back(t);
            return TRUE;
        },
        0);
}
LRESULT CALLBACK proc(HWND h, UINT m, WPARAM a, LPARAM b) {
    switch (m) {
    case WM_DISPLAYCHANGE:
        SetWindowPos(h, nullptr, 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN),
                     SWP_NOACTIVATE | SWP_NOZORDER);
        return 0;
    case WM_HOTKEY:
        ShowWindow(h, SW_RESTORE);
        SetForegroundWindow(h);
        updateTasks();
        show(a == 1 ? 1 : 2, a == 1 ? L"" : known(FOLDERID_Profile));
        return 0;
    case WM_CLOSE:
        if (nativeShell) {
            int answer = MessageBoxW(
                h,
                L"¿Desactivar Ultra Low end y volver a Explorer?\n\nSí: restaurar el escritorio anterior también en "
                L"próximos inicios.\nNo: usar Explorer solo en esta sesión.\nCancelar: seguir en LiteDesk.",
                L"LightDesktop · Ultra Low end", MB_YESNOCANCEL | MB_DEFBUTTON3 | MB_ICONQUESTION);
            if (answer == IDCANCEL)
                return 0;
            if (answer == IDYES && !lite_restore()) {
                MessageBoxW(
                    h, L"No se pudo restaurar el escritorio anterior. Puedes volver a Explorer solo por esta sesión.",
                    L"LiteDesk", MB_OK);
                return 0;
            }
        }
        DestroyWindow(h);
        return 0;
    case WM_SIZE:
        if (a != SIZE_MINIMIZED) {
            scale = min(dpi() / 96.f, min(LOWORD(b) / 640.f, HIWORD(b) / 460.f));
            if (scale <= 0)
                scale = 1;
            W = int(LOWORD(b) / scale + .99f);
            H = int(HIWORD(b) / scale + .99f);
            if (bg)
                DeleteObject(bg);
            bg = nullptr;
            if (query)
                layout();
            InvalidateRect(h, nullptr, FALSE);
        }
        return 0;
    case WM_ACTIVATE:
        if (LOWORD(a) != WA_INACTIVE) {
            updateTasks();
            InvalidateRect(h, nullptr, FALSE);
        }
        return 0;
    case WM_TIMER:
        if (nativeShell && a == 2) {
            KillTimer(h, 2);
            lite_confirm_update();
            return 0;
        }
        if (!IsIconic(h)) {
            SYSTEMTIME t;
            GetLocalTime(&t);
            if (limit != t.wMinute) {
                limit = t.wMinute;
                InvalidateRect(h, nullptr, FALSE);
            }
        }
        return 0;
    case WM_ERASEBKGND:
        return 1;
    case WM_PAINT:
    case WM_PRINTCLIENT: {
        PAINTSTRUCT ps;
        HDC dc = m == WM_PAINT ? BeginPaint(h, &ps) : (HDC)a;
        RECT r;
        GetClientRect(h, &r);
        HDC mem = CreateCompatibleDC(dc);
        if (!bg && theme != 2) {
            bg = CreateCompatibleBitmap(dc, r.right, r.bottom);
            auto old = SelectObject(mem, bg);
            {
                Graphics g(mem);
                g.ScaleTransform(scale, scale);
                landscape(g);
            }
            SelectObject(mem, old);
        }
        HDC src = CreateCompatibleDC(dc);
        auto s = bg ? SelectObject(src, bg) : nullptr;
        auto buf = CreateCompatibleBitmap(dc, r.right, r.bottom);
        auto old = SelectObject(mem, buf);
        if (bg)
            BitBlt(mem, 0, 0, r.right, r.bottom, src, 0, 0, SRCCOPY);
        else {
            Graphics flat(mem);
            flat.Clear(col(0x192436));
        }
        paint(mem);
        BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
        if (s)
            SelectObject(src, s);
        SelectObject(mem, old);
        DeleteObject(buf);
        DeleteDC(mem);
        DeleteDC(src);
        if (m == WM_PAINT)
            EndPaint(h, &ps);
        return 0;
    }
    case WM_MOUSEMOVE:
    case WM_LBUTTONUP: {
        POINT p = {int(short(LOWORD(b)) / scale), int(short(HIWORD(b)) / scale)};
        int id = 0;
        for (auto &v : hits)
            if (PtInRect(&v.r, p))
                id = v.id;
        if (hot != id) {
            hot = id;
            InvalidateRect(h, nullptr, FALSE);
        }
        if (id)
            SetCursor(LoadCursor(nullptr, IDC_HAND));
        if (m == WM_LBUTTONUP)
            act(id ? id : 7);
        return 0;
    }
    case WM_CTLCOLORLISTBOX:
        SetBkColor((HDC)a, RGB(24, 36, 56));
        SetTextColor((HDC)a, RGB(250, 250, 250));
        return (LRESULT)panel;
    case WM_COMMAND:
        if ((HWND)b == query && HIWORD(a) == EN_CHANGE && !refreshing)
            filter();
        else if ((HWND)b == items && HIWORD(a) == LBN_DBLCLK)
            choose();
        return 0;
    case WM_DESTROY:
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProc(h, m, a, b);
}
extern "C" int lite_main(int mode) {
    HINSTANCE inst = GetModuleHandleW(nullptr);
    nativeShell = mode == 1;
    theme = 2;
    SetProcessDPIAware();
    CoInitialize(nullptr);
    GdiplusStartupInput in;
    ULONG_PTR token;
    if (GdiplusStartup(&token, &in, nullptr) != Ok)
        return 1;
    WNDCLASS wc = {};
    wc.hInstance = inst;
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"LiteDeskNative";
    wc.hCursor = LoadCursor(nullptr, IDC_ARROW);
    RegisterClass(&wc);
    win =
        CreateWindow(wc.lpszClassName, L"LiteDesk", WS_POPUP | (nativeShell ? 0 : WS_MINIMIZEBOX) | WS_CLIPCHILDREN, 0,
                     0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), nullptr, nullptr, inst, nullptr);
    if (!win)
        return 1;
    RECT bounds;
    GetClientRect(win, &bounds);
    SendMessage(win, WM_SIZE, 0, MAKELPARAM(bounds.right, bounds.bottom));
    query = CreateWindowEx(WS_EX_CLIENTEDGE, L"EDIT", L"", WS_CHILD | ES_AUTOHSCROLL, 0, 0, 1, 1, win, nullptr, inst,
                           nullptr);
    items = CreateWindow(L"LISTBOX", L"", WS_CHILD | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | WS_VSCROLL, 0, 0, 1, 1, win,
                         nullptr, inst, nullptr);
    if (!query || !items)
        return 1;
    panel = CreateSolidBrush(RGB(24, 36, 56));
    font = CreateFont(-int(19 * dpi() / 96), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, 0, 0, 0, 0, L"Segoe UI");
    for (HWND t : {query, items})
        SendMessage(t, WM_SETFONT, (WPARAM)font, FALSE);
    if (nativeShell) {
        HWND anchor = CreateWindowEx(WS_EX_TOOLWINDOW, L"STATIC", L"LightDesktop Desktop", WS_POPUP, 0, 0,
                                     GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), nullptr, nullptr,
                                     inst, nullptr);
        if (!anchor)
            return 1;
        SetWindowPos(anchor, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        RegisterHotKey(win, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE);
        RegisterHotKey(win, 2, MOD_WIN | MOD_NOREPEAT, 'E');
        // No continuar sin un atajo de rescate independiente del hilo de interfaz.
        HANDLE ready = CreateEventW(nullptr, TRUE, FALSE, nullptr);
        if (!ready)
            return 1;
        HANDLE thread = CreateThread(nullptr, 0, rescue, ready, 0, nullptr);
        HANDLE handles[] = {ready, thread};
        if (!thread || WaitForMultipleObjects(2, handles, FALSE, 5000) != WAIT_OBJECT_0)
            return 1;
        CloseHandle(thread);
        CloseHandle(ready);
    }
    SetTimer(win, 1, 10000, nullptr);
    ShowWindow(win, SW_SHOW);
    UpdateWindow(win);
    if (nativeShell) {
        if (unsigned delay = lite_ready())
            SetTimer(win, 2, delay, nullptr);
    }
    MSG msg;
    while (GetMessage(&msg, nullptr, 0, 0) > 0) {
        if (msg.message == WM_KEYDOWN) {
            auto k = msg.wParam;
            if (k == VK_ESCAPE) {
                if (page)
                    show(0);
                else if (!nativeShell)
                    act(4);
                continue;
            }
            if (k == VK_F2) {
                act(3);
                continue;
            }
            if (k == VK_F5 && page) {
                indexed = false;
                show(page, cwd);
                continue;
            }
            if (!page && (k == VK_SPACE || k == VK_RETURN)) {
                act(1);
                continue;
            }
            if (page && k == VK_RETURN) {
                choose();
                continue;
            }
            if (page && k == VK_TAB) {
                SetFocus(msg.hwnd == query ? items : query);
                continue;
            }
            if (page && msg.hwnd == query && (k == VK_DOWN || k == VK_UP)) {
                SendMessage(items, WM_KEYDOWN, k, msg.lParam);
                continue;
            }
            if (page == 2 && msg.hwnd == items && k == VK_BACK) {
                act(6);
                continue;
            }
        }
        TranslateMessage(&msg);
        DispatchMessage(&msg);
    }
    DeleteObject(bg);
    DeleteObject(font);
    DeleteObject(panel);
    GdiplusShutdown(token);
    CoUninitialize();
    return 0;
}
