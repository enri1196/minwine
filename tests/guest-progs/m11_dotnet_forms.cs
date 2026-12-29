// A Windows Forms program (M11, D1621): a window with a button, a text box,
// a check box and a list. It clicks the button itself with the messages a
// mouse gives (`self` argument: exit code 0 when all checks hold), or waits
// for the user.
// x86: m11_wow64_dotnet_forms
// reference: System.Drawing System.Windows.Forms
using System;
using System.Drawing;
using System.Windows.Forms;

sealed class Window : Form {
    readonly Button button = new Button { Text = "Press", Location = new Point(20, 20), Size = new Size(120, 32) };
    readonly TextBox text = new TextBox { Text = "some text", Location = new Point(20, 70), Width = 200 };
    readonly CheckBox check = new CheckBox { Text = "Check", Location = new Point(20, 100), Checked = true };
    readonly ComboBox list = new ComboBox { Location = new Point(20, 135), Width = 200, DropDownStyle = ComboBoxStyle.DropDownList };
    readonly Label label = new Label { Text = "not pressed", Location = new Point(160, 28), AutoSize = true };
    int presses;
    static int failed;

    static void Check(string name, object got, object want) {
        bool same = Equals(got, want);
        if (!same) failed++;
        Console.WriteLine((same ? "ok " : "FAIL ") + name + "=" + got + (same ? "" : " and not " + want));
    }

    Window(bool self) {
        Text = "m11_dotnet_forms";
        ClientSize = new Size(320, 200);
        list.Items.AddRange(new object[] { "one", "two", "three" });
        list.SelectedIndex = 1;
        Controls.AddRange(new Control[] { button, text, check, list, label });
        button.Click += (s, e) => {
            presses++;
            label.Text = "pressed " + presses;
            Console.WriteLine("click=" + presses);
        };
        Shown += (s, e) => {
            Check("shown", Visible, true);
            Check("size", ClientSize, new Size(320, 200));
            Check("text", text.Text, "some text");
            Check("check", check.Checked, true);
            Check("list", list.SelectedItem, "two");
            if (self) BeginInvoke((Action)Press);
        };
        FormClosed += (s, e) => { if (self) Check("closed", e.CloseReason, CloseReason.UserClosing); };
    }

    static string Row(Bitmap b) {
        string s = "";
        for (int x = 0; x < b.Width; x++) {
            Color c = b.GetPixel(x, 0);
            s += c.ToArgb() == Color.Red.ToArgb() ? "R" : c.ToArgb() == Color.Blue.ToArgb() ? "B" : "?";
        }
        return s;
    }

    static IntPtr At(int x, int y) { return (IntPtr)(y << 16 | x); }

    void Press() {
        const int WM_LBUTTONDOWN = 0x201, WM_LBUTTONUP = 0x202;
        NativeMethods.SendMessageW(button.Handle, WM_LBUTTONDOWN, (IntPtr)1, At(10, 10));
        NativeMethods.SendMessageW(button.Handle, WM_LBUTTONUP, IntPtr.Zero, At(10, 10));
        Check("clicks", presses, 1);
        button.PerformClick();
        Check("label", label.Text, "pressed 2");
        using (var picture = new Bitmap(ClientSize.Width, ClientSize.Height)) {
            DrawToBitmap(picture, new Rectangle(Point.Empty, picture.Size));
            Check("drawn", picture.GetPixel(200, 180).ToArgb(), BackColor.ToArgb());
        }
        // A texture brush: two pixels, tiled and then mirrored.
        using (var two = new Bitmap(2, 1))
        using (var picture = new Bitmap(4, 1))
        using (var g = Graphics.FromImage(picture)) {
            two.SetPixel(0, 0, Color.Red);
            two.SetPixel(1, 0, Color.Blue);
            using (var brush = new TextureBrush(two)) {
                g.FillRectangle(brush, 0, 0, 4, 1);
                Check("tiled", Row(picture), "RBRB");
                brush.WrapMode = System.Drawing.Drawing2D.WrapMode.TileFlipX;
                g.FillRectangle(brush, 0, 0, 4, 1);
                Check("mirrored", Row(picture), "RBBR");
                brush.TranslateTransform(1, 0);
                g.FillRectangle(brush, 0, 0, 4, 1);
                Check("moved", Row(picture), "RRBB");
            }
        }
        var timer = new Timer { Interval = 50 };
        timer.Tick += (s, e) => { timer.Stop(); Check("timer", timer.Enabled, false); Close(); };
        timer.Start();
    }

    [STAThread]
    static int Main(string[] args) {
        // What a handler throws ends the program, which prints it, instead of
        // the dialog that asks the user.
        Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        Check("apartment", System.Threading.Thread.CurrentThread.GetApartmentState(), System.Threading.ApartmentState.STA);
        var window = new Window(args.Length > 0 && args[0] == "self");
        Application.Run(window);
        return failed;
    }
}

static class NativeMethods {
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    public static extern IntPtr SendMessageW(IntPtr window, int message, IntPtr w, IntPtr l);
}
