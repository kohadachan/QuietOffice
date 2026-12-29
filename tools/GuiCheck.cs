// Build with the Windows .NET Framework compiler. Only the child process on the
// new non-interactive window station receives messages or clipboard contents.
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

internal static class GuiCheck {
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Startup {
        public int size;
        public string reserved, desktop, title;
        public int x, y, width, height, col, row, fill, flags;
        public short show, count;
        public IntPtr block, input, output, error;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Child { public IntPtr process, thread; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int x, y, right, bottom; }

    const string User = "user32.dll", Kernel = "kernel32.dll";
    [DllImport(User, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateWindowStation(string name, int flags, int access, IntPtr security);
    [DllImport(User, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool GetUserObjectInformation(IntPtr obj,int index,StringBuilder name,int bytes,out int needed);
    [DllImport(User, EntryPoint="GetUserObjectInformationW", SetLastError=true)]
    static extern bool GetFlags(IntPtr obj,int index,[Out] int[] flags,int bytes,out int needed);
    [DllImport(User, SetLastError=true)] static extern bool SetProcessWindowStation(IntPtr station);
    [DllImport(User)] static extern IntPtr GetProcessWindowStation();
    [DllImport(User, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, int access, IntPtr security);
    [DllImport(User, SetLastError=true)] static extern bool SetThreadDesktop(IntPtr desktop);
    [DllImport(Kernel, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool CreateProcess(string exe, StringBuilder args, IntPtr pa, IntPtr ta,
        bool inherit, int flags, IntPtr env, string dir, ref Startup si, out Child pi);
    [DllImport(Kernel)] static extern bool CloseHandle(IntPtr h);
    [DllImport(Kernel)] static extern int GetCurrentThreadId();
    [DllImport(User)] static extern bool SetProcessDPIAware();
    delegate bool Visit(IntPtr hwnd, IntPtr data);
    [DllImport(User)] static extern bool EnumChildWindows(IntPtr h, Visit cb, IntPtr data);
    [DllImport(User)] static extern bool EnumThreadWindows(int thread, Visit cb, IntPtr data);
    [DllImport(User, CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport(User, CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport(User, CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr SendMessageTimeout(IntPtr h, int msg, IntPtr w, IntPtr l, int flags, int ms, out IntPtr result);
    [DllImport(User, CharSet=CharSet.Unicode, EntryPoint="SendMessageTimeoutW", SetLastError=true)]
    static extern IntPtr SetText(IntPtr h, int msg, IntPtr w, string value, int flags, int ms, out IntPtr result);
    [DllImport(User, SetLastError=true)] static extern bool PostMessage(IntPtr h,int msg,IntPtr w,IntPtr l);
    [DllImport(User, SetLastError=true)] static extern bool AttachThreadInput(int source, int target, bool attach);
    [DllImport(User, SetLastError=true)] static extern bool SetKeyboardState(byte[] state);
    [DllImport(User)] static extern IntPtr GetDlgItem(IntPtr h,int id);
    [DllImport(User)] static extern int GetScrollPos(IntPtr h,int bar);
    [DllImport(User)] static extern bool GetScrollRange(IntPtr h,int bar,out int minimum,out int maximum);
    [DllImport(User)] static extern int GetDpiForWindow(IntPtr h);
    [DllImport(User)] static extern bool GetClientRect(IntPtr h, out Rect rect);
    [DllImport(User)] static extern bool MoveWindow(IntPtr h,int x,int y,int w,int height,bool paint);
    [DllImport(User)] static extern uint GetClipboardSequenceNumber();
    [DllImport(User)] static extern bool OpenClipboard(IntPtr h);
    [DllImport(User)] static extern IntPtr GetClipboardData(int format);
    [DllImport(User)] static extern bool CloseClipboard();
    [DllImport(User)] static extern int CountClipboardFormats();
    [DllImport(User)] static extern IntPtr GetClipboardOwner();
    [DllImport(User)] static extern bool EmptyClipboard();
    [DllImport(Kernel)] static extern IntPtr GlobalLock(IntPtr h);
    [DllImport(Kernel)] static extern bool GlobalUnlock(IntPtr h);
    [DllImport(Kernel)] static extern IntPtr GlobalAlloc(int flags, UIntPtr size);
    [DllImport(Kernel)] static extern IntPtr GlobalFree(IntPtr h);

    [DllImport(Kernel, SetLastError=true)] static extern bool GetExitCodeProcess(IntPtr process,out uint code);
    static readonly IntPtr Zero = IntPtr.Zero;
    static IntPtr window;
    static int tid, passed;
    static bool visual;
    static string folder, output;
    static double scale, left;
    static Process app;
    static void Require(bool ok, string what) {
        if (!ok) throw new Exception(what);
    }
    static void Native(bool ok, string what) {
        if (!ok) {
            int err=Marshal.GetLastWin32Error();
            throw new Win32Exception(err,what+" (Win32 "+err+")");
        }
    }
    static void Check(bool ok, string what) {
        Require(ok, what);
        Console.WriteLine("PASS " + (++passed) + "  " + what);
    }
    static void Until(Func<bool> ok, string what) {
        var timer = Stopwatch.StartNew();
        while (!ok()) {
            Require(!app.HasExited, "Viewer exited during " + what + " (" + app.Id + ")");
            Require(timer.ElapsedMilliseconds < 8000, "Timeout during " + what);
            Thread.Sleep(20);
        }
    }
    static IntPtr Find(string cls) {
        IntPtr found = Zero;
        EnumThreadWindows(tid, delegate(IntPtr h, IntPtr data) {
            var name = new StringBuilder(128);
            GetClassName(h, name, name.Capacity);
            if (name.ToString() != cls) return true;
            found = h;
            return false;
        }, Zero);
        return found;
    }
    static string Title() {
        var s = new StringBuilder(512);
        GetWindowText(window, s, s.Capacity);
        return s.ToString();
    }
    static void Send(IntPtr hwnd, int message, int w, int l) {
        IntPtr result;
        Native(SendMessageTimeout(hwnd,message,(IntPtr)w,(IntPtr)l,2,4000,out result)!=Zero, "Window message " + message);
    }
    // Set only the private thread input queue state, never global keyboard input.
    static void WithModifiers(int message, int w, int l, bool ctrl, bool shift) {
        int driver = GetCurrentThreadId();
        Native(AttachThreadInput(driver,tid,true),"Attach to viewer's input queue");
        try {
            var keys = new byte[256];
            if(ctrl) keys[0x11] = 128;
            if(shift) keys[0x10] = 128;
            Native(SetKeyboardState(keys),"Set modifier");
            Send(window,message,w,l);
        } finally {
            SetKeyboardState(new byte[256]);
            AttachThreadInput(driver,tid,false);
        }
    }
    static void Key(int key, bool ctrl = false, bool shift = false) {
        WithModifiers(0x100,key,1,ctrl,shift);
    }
    static int ScrollRange() {
        int min,max;
        Require(GetScrollRange(window,1,out min,out max),"Read scroll extent");
        return max-min;
    }
    static void ClearTestCopy() {
        if (window!=Zero && OpenClipboard(Zero)) {
            try { if (GetClipboardOwner()==window) EmptyClipboard(); }
            finally { CloseClipboard(); }
        }
    }
    static string Copy(bool all = false) {
        if (all) Key(65,true);
        uint seq = GetClipboardSequenceNumber();
        Key(67,true);
        Require(GetClipboardSequenceNumber()!=seq, "Copy returned no new selection for " + Title());
        Require(OpenClipboard(Zero), "Open test clipboard");
        try {
            IntPtr handle=GetClipboardData(13), ptr=GlobalLock(handle);
            Require(ptr!=Zero, "CF_UNICODETEXT");
            try { return Marshal.PtrToStringUni(ptr); } finally { GlobalUnlock(handle); }
        } finally { CloseClipboard(); }
    }
    static void Search(string query) {
        Key(70,true);
        IntPtr dialog=Zero;
        Until(delegate { return (dialog=Find("#32770"))!=Zero && GetDlgItem(dialog,0x480)!=Zero; }, "Find dialog");
        IntPtr result;
        Native(SetText(GetDlgItem(dialog,0x480),12,Zero,query,2,3000,out result)!=Zero,"Set search term");
        Send(GetDlgItem(dialog,1),0xf5,0,0);
        Send(dialog,0x10,0,0);
        Until(delegate { return Find("#32770")==Zero; }, "Close Find");
    }
    static void TestOpenDialog() {
        // Ctrl+O runs a modal dialog. Keep Ctrl in the private queue until it opens.
        int driver = GetCurrentThreadId();
        Native(AttachThreadInput(driver,tid,true),"Attach for open dialog");
        IntPtr dialog=Zero;
        try {
            var keys = new byte[256];
            keys[0x11] = 128;
            Native(SetKeyboardState(keys),"Set Ctrl");
            Native(PostMessage(window,0x100,(IntPtr)79,(IntPtr)1),"Ctrl+O");
            Until(delegate { return (dialog=Find("#32770"))!=Zero; }, "Open dialog");
        } finally {
            SetKeyboardState(new byte[256]);
            AttachThreadInput(driver,tid,false);
        }
        IntPtr edit=Zero;
        Until(delegate {
            edit = GetDlgItem(dialog,0x480);
            if(edit==Zero) {
                IntPtr combo=GetDlgItem(dialog,0x47c);
                if(combo!=Zero) EnumChildWindows(combo,delegate(IntPtr child,IntPtr data) {
                    var cls=new StringBuilder(32);
                    GetClassName(child,cls,cls.Capacity);
                    if(cls.ToString()!="Edit") return true;
                    edit=child;
                    return false;
                },Zero);
            }
            return edit!=Zero && GetDlgItem(dialog,1)!=Zero;
        }, "Open dialog filename control");
        const string name = "表示 確認.pptx";
        string path=Path.Combine(folder,name);
        IntPtr result;
        // Let the shell finish filling the filename control before editing it.
        Thread.Sleep(350);
        Native(SetText(edit,12,Zero,path,2,3000,out result)!=Zero && result!=Zero,"Choose synthetic document");
        Native(SendMessageTimeout(edit,14,Zero,Zero,2,3000,out result)!=Zero,"Read filename length");
        Require(result.ToInt32()==path.Length,"Open dialog received the test filename");
        Native(PostMessage(dialog,0x111,(IntPtr)1,GetDlgItem(dialog,1)),"Open synthetic document");
        Loaded(name);
        Check(Copy(true).Contains("予約"),"Ctrl+O reads a Japanese path containing spaces");
    }
    static void Loaded(string name) {
        Until(delegate { return Title().StartsWith(name+"  ",StringComparison.Ordinal); }, "Loading " + name);
        Thread.Sleep(90);
    }
    static void Drop(string name, bool wait = true) {
        byte[] bytes=Encoding.Unicode.GetBytes(Path.Combine(folder,name)+"\0\0");
        IntPtr data=GlobalAlloc(0x42,(UIntPtr)(20+bytes.Length));
        IntPtr ptr=GlobalLock(data);
        Require(ptr!=Zero, "Prepare test drop");
        Marshal.WriteInt32(ptr,20);
        Marshal.WriteInt32(ptr,16,1);
        Marshal.Copy(bytes,0,IntPtr.Add(ptr,20),bytes.Length);
        GlobalUnlock(data);
        bool sent=PostMessage(window,0x233,data,Zero);
        if(!sent) GlobalFree(data);
        Native(sent,"WM_DROPFILES");
        if(wait) Loaded(name);
    }

    static int Px(double x) { return (int)Math.Round(x * scale); }
    static void Size(int width, int height) {
        Require(MoveWindow(window, 20,20,Px(width),Px(height),true), "Resize");
        Thread.Sleep(100);
        Rect r;
        Require(GetClientRect(window,out r),"Client rectangle");
        left = (r.right/scale - 800)/2;
    }
    static Bitmap Shot(string name) {
        Rect r;
        Require(GetClientRect(window,out r) && visual,"Test viewer client");
        // WM_APP is handled only in the Rust test build, on the UI thread.
        Send(window,0x8000,0,0);
        var bytes=new byte[checked(r.right*r.bottom*4)];
        using(var file=new FileStream(Path.Combine(output,"frame.bgra"),FileMode.Open,
            FileAccess.Read,FileShare.None,4096,FileOptions.DeleteOnClose)) {
            Require(file.Length==bytes.Length,"Frame dimensions for "+name);
            int pos=0;
            while(pos<bytes.Length) {
                int count=file.Read(bytes,pos,bytes.Length-pos);
                Require(count!=0,"Short read for "+name);
                pos+=count;
            }
        }
        var bitmap = new Bitmap(r.right,r.bottom,PixelFormat.Format32bppRgb);
        var data=bitmap.LockBits(new Rectangle(0,0,r.right,r.bottom),ImageLockMode.WriteOnly,bitmap.PixelFormat);
        try {
            Require(data.Stride==r.right*4,"Frame stride");
            Marshal.Copy(bytes,0,data.Scan0,bytes.Length);
        } finally { bitmap.UnlockBits(data); }
        bitmap.Save(Path.Combine(output,name+".png"),ImageFormat.Png);
        return bitmap;
    }
    static int Ink(Bitmap b, double x, double y, double w, double h, Func<Color,bool> matches) {
        int count=0;
        for(int i=Px(y);i<Math.Min(b.Height,Px(y+h));i++)
            for(int j=Px(x);j<Math.Min(b.Width,Px(x+w));j++)
                if(matches(b.GetPixel(j,i))) count++;
        return count;
    }
    static bool Dark(Color p) { return p.R<125 && p.G<125 && p.B<160; }
    static bool Red(Color p) { return p.R>135 && p.B<100 && p.G<100; }
    static bool White(Color p) { return p.R>235 && p.G>235 && p.B>235; }
    static Color OnSlide(Bitmap b, int x, int y) { return b.GetPixel(Px(left+x),Px(18+y)); }
    static void Click(int x,int y) { ClickClient(left+x,y+18); }
    static void ClickClient(double x,double y) {
        int pt=Px(x) | (Px(y)<<16);
        Send(window,0x201,1,pt);
        Send(window,0x202,0,pt);
        Thread.Sleep(65);
    }
    static void TestSlideDrawings() {
        Drop("cards.pptx");
        if (visual) using(var shot=Shot("cards")) {
            Check(Dark(OnSlide(shot,550,150)) && White(OnSlide(shot,130,150)) &&
                Ink(shot,left+110,130,380,98,Dark)>100, "Automatic dark text on a separate white card");
            Check(Dark(OnSlide(shot,130,280)) && Ink(shot,left+110,280,380,98,White)>100,
                "Light text on the nearest dark card over a white plate");
        }
        Click(300,160);
        Check(Copy()=="Light card","Text visible before selection also copies");
        Drop("layers.pptx");
        if (visual) using(var shot=Shot("covered"))
            Check(Ink(shot,left+110,130,380,98,Dark)==0,"White foreground shape covers the label");
        Click(300,160);
        Check(Copy()=="Covered label","Selecting the covered text permits copy");
        if (visual) using(var shot=Shot("revealed"))
            Check(Ink(shot,left+110,130,380,98,Dark)>100,
                "Selecting the covered text reveals it");
        Key(27);
        Thread.Sleep(80);
        if (visual) using(var shot=Shot("restored"))
            Check(Ink(shot,left+110,130,380,98,Dark)==0,"Esc restores the original layer order");
        Search("Covered");
        Thread.Sleep(80);
        Check(Copy()=="Covered label","Find copies the selected hidden text");
        if (visual) using(var shot=Shot("found"))
            Check(Ink(shot,left+110,130,380,98,Dark)>100,
                "Find reveals hidden text in a single box");
        Drop("connector.pptx");
        if (visual) using(var shot=Shot("connector")) {
            Check(Red(OnSlide(shot,150,150)) && !Red(OnSlide(shot,200,150)),
                "Reflected elbow uses its custom bend position");
            Check(Ink(shot,left+280,109,8,5,Red)>5 && Ink(shot,left+280,122,8,5,Red)>5 &&
                !Red(OnSlide(shot,310,100)), "Arrowhead points right and stops at the endpoint");
        }
        Drop("markers.pptx");
        if (visual) using(var shot=Shot("markers")) {
            Check(Ink(shot,left+210,70,170,265,Red)>5 && Ink(shot,left+450,70,185,265,Red)>5 &&
                Ink(shot,left+390,70,40,265,Red)==0, "Line chart shows both markers without a connecting stroke");
        }
        Drop("pie.pptx");
        if (visual) using(var shot=Shot("pie")) {
            Check(Ink(shot,left+110,76,575,330,Red)>4000 &&
                Ink(shot,left+110,76,575,330,delegate(Color p) {
                    return p.B>210 && p.R<60 && p.G<90;
                })>4000, "Pie slices remain colored despite white outlines");
        }
    }
    static void TestSlides() {
        const string label = "予約を受け付けました";
        if (visual) using(var shot=Shot("contrast")) {
            Check(White(OnSlide(shot,150,150)) && Ink(shot,left+108,126,380,104,Dark)>120,
                "PPTX hidden master leaves readable text on white before selection");
        }
        Click(300,160);
        Check(Copy()==label, "Select and copy the visible label");
        Key(27);
        uint seq=GetClipboardSequenceNumber();
        Key(67,true);
        Check(seq==GetClipboardSequenceNumber(),"Esc cancels selection");
        Search("閉館");
        Check(Copy().Contains("閉館時刻") && GetScrollPos(window,1)>0,"Find across slides");
        Key(0x72);
        Check(Copy().Contains("閉館時刻"),"F3 wraps");
        Key(0x72,false,true);
        Check(Copy().Contains("閉館時刻"),"Shift+F3 finds backwards");
        Key(0x24,true);
        Send(window,0x20a,-120<<16,0);
        Check(GetScrollPos(window,1)>0,"Mouse wheel scrolls slides");
        Key(0x24,true);
        Check(GetScrollPos(window,1)==0,"Ctrl+Home returns to the top");
        int extent=ScrollRange();
        WithModifiers(0x20a,120<<16,0,true,false);
        Check(ScrollRange()>extent,"Ctrl+wheel enlarges the slides");
        WithModifiers(0x20a,-120<<16,0,true,false);
        Check(Math.Abs(ScrollRange()-extent)<=1,"Ctrl+wheel restores the initial scale");
        TestSlideDrawings();
        Drop("rotate.pptx");
        if (visual) using(var shot=Shot("rotation")) {
            Check(Dark(OnSlide(shot,250,60)) && Ink(shot,left+275,92,50,67,White)>35,
                "Rotated text and banner share their orientation");
        }
        Click(300,80);
        Check(Copy()==label,"Rotated hit testing and copy");
        Size(660,470);
        Check(Copy()==label,"Selection survives compact resize");
        Size(960,680);
        Drop("fade.pptx");
        if (visual) using(var shot=Shot("static")) Check(Red(OnSlide(shot,150,150)), "Animation is static by default");
        Key(32);
        Thread.Sleep(65);
        if (visual) using(var shot=Shot("entrance")) Check(White(OnSlide(shot,150,150)), "Space starts playback");
        Key(27);
        Thread.Sleep(65);
        if (visual) using(var shot=Shot("cancel")) Check(Red(OnSlide(shot,150,150)), "Esc restores static view");
        Drop("chart.pptx");
        Check(Copy(true).Contains("2024/1/1"),"Chart date label");
        Drop("org.pptx");
        Check(Copy(true).StartsWith("代表\r\n受付\r\n広報"),"SmartArt reading order");
        Drop("slides.ppt");
        Check(Copy(true)=="図書室のご案内\r\nOPEN\r\n13:00","PPT latest revision, full selection");
        Key(27);
        Thread.Sleep(70);
        if (visual) using(var shot=Shot("binary")) Check(Red(OnSlide(shot,130,230)),"PPT embedded picture");
        Key(0x22);
        Check(GetScrollPos(window,1)>0,"Page Down");
        Key(0x21);
        Check(GetScrollPos(window,1)==0,"Page Up");
    }
    static void TestWord() {
        Drop("hidden.docx");
        Check(Copy(true)=="ReadMe","DOCX hidden text excluded, direct override kept");
        Drop("changes.doc");
        Check(Copy(true)=="A–B新価格","DOC tracked deletion absent from clipboard");
        Drop("table.docx");
        string all=Copy(true);
        Check(all.Contains("会議 & 記録") && all.Contains("金額") && all.Contains("税込")
            && all.Contains("新") && !all.Contains("旧"),"DOCX formatted rows, table and revisions");
        Search("記録");
        Check(Copy()=="会議 & 記録","Find and copy a single paragraph");
        for(int n=2;n<=3;n++) {
            Drop("vertical"+n+".docx");
            if (visual) using(var shot=Shot("vertical"+n)) {
                for(int i=0;i<n;i++) {
                    int count=Ink(shot,0,46+360*i/n,shot.Width/scale,360/n-20,Red);
                    Check(count>65,"DOCX vertical prose in band "+(i+1)+"/"+n);
                }
            }
            Check(Copy(true)==String.Concat(System.Linq.Enumerable.Repeat("縦書きの図書室へようこそ。",6)),
                "All vertical text copied once ("+n+")");
        }
    }
    // Compare the actual value bar with the same text in an ordinary cell.
    static string ValueBar(string name) {
        using(var shot=Shot(name)) {
            var bits=new StringBuilder();
            for(int y=Px(1);y<Px(23);y++)
                for(int x=Px(90);x<Px(225);x++)
                    bits.Append(Dark(shot.GetPixel(x,y))?'x':' ');
            return bits.ToString();
        }
    }
    static void TestSheets() {
        string first=null,second=null,negative=null;
        if(visual) {
            Drop("valuebar.xlsx");
            first=ValueBar("reference-first");
            ClickClient(130,54);
            second=ValueBar("reference-second");
            ClickClient(202,54);
            negative=ValueBar("reference-minus");
            Require(first.Contains("x") && second.Contains("x") && negative.Contains("x") && first!=second,
                "Distinct reference text in the value bar");
        }
        Drop("book.xls");
        Check(Copy(true)=="ABC","XLS mini-stream");
        Drop("controls.xls");
        var allCells=Copy(true);
        Search("First");
        if(visual) Check(ValueBar("control-first")==first,"Value bar paints the first control label");
        Check(Copy()=="☑ First","Search copies checkbox text instead of its underlying cell");
        Search("Second");
        if(visual) Check(ValueBar("control-second")==second,"Value bar paints the second control label");
        Check(Copy()=="○ Second","Search distinguishes controls on the same cell");
        Check(Copy(true)==allCells,"Ctrl+A after a shape hit returns to the sheet");
        if(visual) Check(!ValueBar("control-reset").Contains("x"),"Ctrl+A restores the blank cell in the value bar");
        Drop("precision.xlsx");
        Check(Copy(true)=="2023/3/16 0:00\t1,234.6 million","Excel midnight rollover and scaled decimal value");
        Drop("negative.xlsx");
        ClickClient(203,54);
        if (visual) using(var shot=Shot("negative")) {
            Check(Ink(shot,50,46,59,16,Red)>5 && Ink(shot,114,46,59,16,Red)==0 &&
                Ink(shot,114,46,59,16,Dark)>5, "Only the negative value appears in red");
        }
        Check(Copy(true)=="-1,234\t1,234\t\t\t42","Copy keeps the negative sign and empty shared cells");
        Search("-1,234");
        if(visual) Check(ValueBar("negative-value")==negative,"Value bar paints the signed amount");
        Check(Copy()=="-1,234","The minus sign in the value bar is searchable");
        Drop("hatch.xlsx");
        ClickClient(130,54); // Remove the selection tint from A1 without scrolling.
        if (visual) using(var shot=Shot("hatch")) {
            Check(Ink(shot,50,46,59,16,delegate(Color p) {
                    return p.R>=185 && p.R<197 && p.G==p.R && p.B==p.R;
                })>300 && Ink(shot,50,46,59,16,delegate(Color p) {
                    return p.R<70 && p.G<70 && p.B<70;
                })>5,"Automatic hatch background leaves black Excel text visible");
        }
        Drop("gradient.xlsx");
        ClickClient(130,54); // Remove the selection tint from A1 without scrolling.
        if (visual) using(var shot=Shot("gradient")) {
            Check(Ink(shot,50,46,59,16,Dark)>300 &&
                Ink(shot,50,46,59,16,delegate(Color p) {
                    return p.R>165 && p.G>165 && p.B>165;
                })>5,"White Excel text contrasts with its shaded cell");
        }
        Drop("validation.xlsx");
        Check(Copy(true)=="42","XLSX with validation and sparkline extensions opens");
        Key(0x21,true);
        Check(Copy(true)=="42\t43\t=A1+2","XLSX cached values and formula fallback");
        int a=Px(60)|(Px(54)<<16), b=Px(130)|(Px(54)<<16);
        Send(window,0x201,1,a);
        Send(window,0x200,1,b);
        Send(window,0x202,0,b);
        Check(Copy()=="42\t43","Drag across two cells");
        Search("43");
        Check(Copy()=="43","Find a single spreadsheet cell");
        Key(0x22,true);
        Check(Copy(true)=="42","Next worksheet");
        Drop("merged.xlsx");
        int from=Px(500)|(Px(185)<<16), to=Px(150)|(Px(145)<<16);
        Send(window,0x201,1,from);
        Send(window,0x200,1,to);
        Send(window,0x202,0,to);
        Check(Copy()=="12\t\t\t\t\t34\t\t\t\t"+String.Concat(System.Linq.Enumerable.Repeat("\r\n"+new string('\t',9),6)),
            "Reverse drag includes both merged blocks and their full height");
        ClickClient(500,185);
        Check(Copy()=="34","Single merged cell copies only its value");
        Drop("pictures.xlsx");
        Check(Copy(true)=="42","Floating pictures do not expand the copied cell range");
        if(visual) using(var shot=Shot("sheet-pictures")) {
            Check(Ink(shot,160,70,65,40,Red)>2000 && Ink(shot,320,70,65,40,Red)>2000,
                "Both worksheet picture anchor types are visible");
            Check(Ink(shot,111,63,44,44,delegate(Color p){return p.B>190 && p.R<80;})>100,
                "Worksheet annotation is above the picture");
        }
    }

    static void TestTransitions() {
        Drop("broken.xlsx");
        uint sequence = GetClipboardSequenceNumber();
        Key(65,true);
        Key(67,true);
        Check(GetClipboardSequenceNumber()==sequence,"Broken input clears the previous document");
        Drop("book.xls",false);
        Drop("changes.doc",false);
        Drop("org.pptx");
        Check(Copy(true).Contains("広報"),"Last of three rapid drops wins");
        Drop("reload.pptx");
        Check(Copy(true).Contains("予約"),"Reload sample initially visible");
        File.Copy(Path.Combine(folder,"chart.pptx"),Path.Combine(folder,"reload.pptx"),true);
        Key(0x74);
        Until(delegate {
            uint s=GetClipboardSequenceNumber();
            Key(65,true);
            Key(67,true);
            return s!=GetClipboardSequenceNumber();
        }, "F5 reload");
        Check(Copy(true).Contains("2024/1/1"),"F5 renders new contents of the same path");
        Drop("slides.ppt");
        if (visual) using(var shot=Shot("red")) Check(Red(OnSlide(shot,130,230)),"Original picture in cache");
        Drop("blue.docx");
        if (visual) using(var shot=Shot("blue")) {
            Check(Ink(shot,0,0,shot.Width/scale,500,delegate(Color p) {
                return p.B>210 && p.R<60 && p.G<60;
            })>15,"Switching files invalidates the previous picture cache");
        }
        Drop("book.xls");
        Check(Copy(true)=="ABC", "Can continue after errors, reloads and format changes");
    }
    static void Run(string exe) {
        // Let Windows name the non-interactive station for this logon.
        // Verify separation before opening the clipboard or creating a window.
        IntPtr original=GetProcessWindowStation();
        IntPtr station = CreateWindowStation(null,0,0x37f,Zero);
        Native(station!=Zero,"Create an isolated window station");
        int needed;
        var stationName=new StringBuilder(512);
        Native(GetUserObjectInformation(station,2,stationName,stationName.Capacity*2,out needed),"Identify new station");
        string name=stationName.ToString();
        var flags=new int[3];
        Native(GetFlags(station,1,flags,12,out needed),"Check window station flags");
        var initialName=new StringBuilder(512);
        Native(GetUserObjectInformation(original,2,initialName,initialName.Capacity*2,out needed),"Identify original station");
        Require(name.Length>0 && (flags[2]&1)==0 && !name.Equals("WinSta0", StringComparison.OrdinalIgnoreCase)
            && !name.Equals(initialName.ToString(),StringComparison.OrdinalIgnoreCase),
            "Refusing to run on an interactive station");
        Native(SetProcessWindowStation(station) && GetProcessWindowStation()==station,"Use private test clipboard");
        string desktopName="QuietOfficeTest"+Guid.NewGuid().ToString("N");
        IntPtr desktop = CreateDesktop(desktopName,Zero,Zero,0,0xf01ff,Zero);
        Native(desktop!=Zero && SetThreadDesktop(desktop),"Create a separate test desktop");
        Native(OpenClipboard(Zero),"Check isolated clipboard");
        try { Require(CountClipboardFormats()==0,"The non-interactive clipboard must be empty"); }
        finally { CloseClipboard(); }
        SetProcessDPIAware();
        string input = "表示 確認.pptx";
        var cmd=new StringBuilder("\""+exe+"\" \""+Path.Combine(folder,input)+"\"");
        if(visual) cmd.Append(" --ignored --exact tests::gui_session --test-threads=1");
        var info=new Startup();
        info.size=Marshal.SizeOf(info);
        info.desktop=name+@"\"+desktopName;
        Child child;
        var elapsed=Stopwatch.StartNew();
        Native(CreateProcess(exe,cmd,Zero,Zero,false,0,Zero,output,ref info,out child),"Launch viewer");
        try {
            tid = child.tid;
            app = Process.GetProcessById(child.pid);
            Until(delegate {
                if(!visual) return (window=Find("QuietOffice"))!=Zero;
                app.Refresh();
                foreach(ProcessThread thread in app.Threads) {
                    tid=thread.Id;
                    if((window=Find("QuietOffice"))!=Zero) return true;
                }
                return false;
            }, "Open viewer");
            Until(delegate { return Title().StartsWith(input+"  ",StringComparison.Ordinal); }, "Command-line file");
            Console.WriteLine("Title after {0} ms, DPI {1}", elapsed.ElapsedMilliseconds,GetDpiForWindow(window));
            scale = GetDpiForWindow(window)/96.0;
            Size(960,680);
            Check(Title().EndsWith("QuietOffice"),"Unicode file name with spaces");
            TestSlides();
            TestWord();
            TestSheets();
            TestTransitions();
            TestOpenDialog();
            app.Refresh();
            Console.WriteLine("Peak working set {0:N1} MiB", app.PeakWorkingSet64/1048576.0);
            ClearTestCopy();
            Native(PostMessage(window,0x10,Zero,Zero),"Close viewer");
            uint exit;
            Require(app.WaitForExit(5000),"Viewer did not exit");
            Native(GetExitCodeProcess(child.process,out exit),"Get viewer exit code");
            Check(exit==0,"Clean exit");
        } finally {
            if (app!=null) {
                if(!app.HasExited && window!=Zero) {
                    ClearTestCopy();
                    PostMessage(window,0x10,Zero,Zero);
                }
                if(!app.WaitForExit(4000)) app.Kill();
                app.Dispose();
            }
            CloseHandle(child.thread);
            CloseHandle(child.process);
        }
    }
    static int Main(string[] args) {
        try {
            visual=args.Length==4 && args[3]=="--render";
            folder=Path.GetFullPath(args[1]);
            output=Path.GetFullPath(args[2]);
            Run(Path.GetFullPath(args[0]));
            Console.WriteLine("PASS all {0} GUI checks",passed);
            return 0;
        } catch(Exception e) {
            Console.Error.WriteLine("FAIL after {0} checks. {1}",passed,e);
            return 1;
        }
    }
}
