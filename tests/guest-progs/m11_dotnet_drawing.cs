// System.Drawing without a window (M11, D1623).
// reference: System.Drawing
// x86: m11_wow64_dotnet_drawing
//
// System.Drawing over our gdiplus.dll (D1623), on bitmaps only, so it needs
// no display: matrices, regions, clips, pixels and their formats, pictures
// from streams, texture brushes, image attributes, fonts and string formats.
// Each line checks one documented rule: "ok name", or "FAIL name" with the
// value found. Exit code 0 when all hold.
using System;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Drawing.Text;
using System.IO;
using System.Runtime.InteropServices;

static class Drawing
{
    static int failed;

    static void Is(string name, object found, object wanted)
    {
        bool ok = Equals(found, wanted);
        if (!ok) failed++;
        Console.WriteLine(ok ? "ok " + name : "FAIL " + name + ": " + found + ", not " + wanted);
    }

    static void Throws<T>(string name, Action run) where T : Exception
    {
        // .NET Framework's own classes check some arguments first and throw a
        // class derived from the one a GDI+ status becomes.
        object found = "nothing";
        try { run(); } catch (Exception e) { found = e is T ? typeof(T) : e.GetType(); }
        Is(name, found, typeof(T));
    }

    static int At(Bitmap b, int x, int y) { return b.GetPixel(x, y).ToArgb(); }

    static readonly int Red = Color.Red.ToArgb(), Blue = Color.Blue.ToArgb(), Lime = Color.Lime.ToArgb();
    static readonly int White = Color.White.ToArgb();

    static Bitmap Filled(int w, int h, Color c, PixelFormat f = PixelFormat.Format32bppArgb)
    {
        var b = new Bitmap(w, h, f);
        using (var g = Graphics.FromImage(b)) g.Clear(c);
        return b;
    }

    static void Matrices()
    {
        using (var m = new Matrix(2, 0, 0, 3, 5, 7))
        {
            Is("matrix-identity", m.IsIdentity, false);
            Is("matrix-invertible", m.IsInvertible, true);
            m.Translate(1, 1);
            Is("matrix-prepend", m.Elements[4] + "," + m.Elements[5], "7,10");
            m.Translate(1, 1, MatrixOrder.Append);
            Is("matrix-append", m.Elements[4] + "," + m.Elements[5], "8,11");
            m.Scale(2, 2);
            Is("matrix-scale", m.Elements[0] + "," + m.Elements[3], "4,6");
            using (var n = m.Clone())
            {
                n.Invert();
                n.Multiply(m);
                Is("matrix-inverse", string.Join(",", Array.ConvertAll(n.Elements, e => Math.Round(e, 4).ToString())), "1,0,0,1,0,0");
            }
            m.Reset();
            Is("matrix-reset", m.IsIdentity, true);
        }
        using (var flat = new Matrix(0, 0, 0, 0, 1, 1))
            Throws<ArgumentException>("matrix-singular", flat.Invert);
    }

    static void Regions()
    {
        using (var b = new Bitmap(40, 40))
        using (var g = Graphics.FromImage(b))
        using (var r = new Region(new Rectangle(0, 0, 10, 10)))
        {
            Is("region-bounds", r.GetBounds(g), new RectangleF(0, 0, 10, 10));
            r.Intersect(new Rectangle(5, 5, 10, 10));
            Is("region-intersect", r.GetBounds(g), new RectangleF(5, 5, 5, 5));
            r.Union(new RectangleF(20, 20, 5, 5));
            Is("region-union", r.GetBounds(g), new RectangleF(5, 5, 20, 20));
            r.Exclude(new Rectangle(20, 20, 5, 5));
            Is("region-exclude", r.GetBounds(g), new RectangleF(5, 5, 5, 5));
            r.Xor(new Rectangle(5, 5, 5, 5));
            Is("region-xor", r.IsEmpty(g), true);
            r.MakeInfinite();
            Is("region-infinite", r.IsInfinite(g), true);
            using (var f = new Region(new RectangleF(1, 1, 2, 2)))
            {
                f.Translate(1f, 2f);
                var h = f.GetHrgn(g);
                using (var c = Region.FromHrgn(h)) Is("region-hrgn", c.GetBounds(g), new RectangleF(2, 3, 2, 2));
                f.ReleaseHrgn(h);
            }
            r.MakeEmpty();
            Is("region-empty", r.IsEmpty(g), true);
            using (var a = new Region(new Rectangle(1, 2, 3, 4)))
            using (var c = a.Clone())
            {
                Is("region-equal", a.Equals(c, g), true);
                c.Translate(1, 0);
                Is("region-translate", c.GetBounds(g), new RectangleF(2, 2, 3, 4));
                Is("region-unequal", a.Equals(c, g), false);
                a.Union(c);
                Is("region-region", a.GetBounds(g), new RectangleF(1, 2, 4, 4));
            }
        }
    }

    static void Clips()
    {
        using (var b = Filled(20, 20, Color.White))
        using (var g = Graphics.FromImage(b))
        {
            g.SetClip(new Rectangle(2, 2, 4, 4));
            Is("clip-bounds", g.ClipBounds, new RectangleF(2, 2, 4, 4));
            g.TranslateClip(4, 0);
            g.FillRectangle(Brushes.Red, 0, 0, 20, 20);
            Is("clip-inside", At(b, 6, 2), Red);
            Is("clip-outside", At(b, 5, 2), White);
            var kept = g.Save();
            g.ResetClip();
            g.TranslateTransform(3, 0);
            g.PageScale = 1;
            Is("transform", g.Transform.Elements[4], 3f);
            g.Restore(kept);
            Is("restored-clip", g.ClipBounds, new RectangleF(6, 2, 4, 4));
            Is("restored-transform", g.Transform.IsIdentity, true);
            using (var r = new Region(new Rectangle(0, 0, 1, 1))) g.SetClip(r, CombineMode.Replace);
            g.Clear(Color.Blue);
            Is("clear-clips", At(b, 0, 0) == Blue && At(b, 1, 0) == White, true);
            g.IntersectClip(new Rectangle(5, 5, 2, 2));
            Is("clip-empty", g.IsClipEmpty, true);
            g.ResetClip();
            g.MultiplyTransform(new Matrix(1, 0, 0, 1, 4, 4));
            g.FillRectangle(Brushes.Lime, 0, 0, 1, 1);
            Is("multiply-transform", At(b, 4, 4), Lime);
            using (var m = new Matrix(1, 0, 0, 1, 6, 6)) g.Transform = m;
            g.FillRectangle(Brushes.Lime, 0f, 0f, 1f, 1f);
            Is("set-transform", At(b, 6, 6), Lime);
            g.ResetTransform();
            g.SetClip(new RectangleF(1, 1, 3, 3));
            g.TranslateClip(1f, 1f);
            Is("clip-float", g.ClipBounds, new RectangleF(2, 2, 3, 3));
            g.ResetClip();
            g.InterpolationMode = InterpolationMode.NearestNeighbor;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.CompositingMode = CompositingMode.SourceCopy;
            g.CompositingQuality = CompositingQuality.HighSpeed;
            g.TextRenderingHint = TextRenderingHint.AntiAlias;
            g.PageUnit = GraphicsUnit.Pixel;
            Is("graphics-state", g.InterpolationMode + "," + g.PixelOffsetMode + "," + g.SmoothingMode + ","
                + g.CompositingMode + "," + g.CompositingQuality + "," + g.TextRenderingHint + "," + g.PageUnit,
                "NearestNeighbor,Half,AntiAlias,SourceCopy,HighSpeed,AntiAlias,Pixel");
            g.Flush();
        }
    }

    static void Shapes()
    {
        using (var b = Filled(20, 20, Color.White))
        using (var g = Graphics.FromImage(b))
        using (var pen = new Pen(Color.Blue, 1))
        {
            Is("pen", pen.Color.ToArgb() == Blue && pen.Width == 1f, true);
            g.DrawLine(pen, 1f, 1f, 8f, 1f);
            Is("line", At(b, 4, 1), Blue);
            g.DrawRectangle(pen, 2f, 4f, 6f, 6f);
            Is("rectangle", At(b, 2, 7) == Blue && At(b, 8, 7) == Blue && At(b, 5, 7) == White, true);
            g.FillEllipse(Brushes.Red, 10f, 0f, 9f, 9f);
            Is("ellipse", At(b, 14, 4) == Red && At(b, 10, 0) == White, true);
            g.FillPolygon(Brushes.Lime, new[] { new PointF(0, 12), new PointF(8, 12), new PointF(0, 20) });
            Is("polygon", At(b, 1, 13) == Lime && At(b, 7, 18) == White, true);
            var star = new[] { new Point(10, 10), new Point(20, 10), new Point(20, 20), new Point(10, 20),
                new Point(10, 10), new Point(20, 10), new Point(20, 20), new Point(10, 20) };
            g.FillPolygon(Brushes.Red, star, FillMode.Alternate);
            Is("polygon-alternate", At(b, 15, 15), White);
            g.FillPolygon(Brushes.Red, star, FillMode.Winding);
            Is("polygon-winding", At(b, 15, 15), Red);
        }
    }

    static void Pixels()
    {
        using (var b = new Bitmap(4, 4, PixelFormat.Format24bppRgb))
        {
            b.SetPixel(1, 2, Color.Red);
            Is("set-pixel", At(b, 1, 2), Red);
            Throws<ArgumentException>("get-pixel-outside", () => b.GetPixel(4, 0));
            var d = b.LockBits(new Rectangle(0, 0, 4, 4), ImageLockMode.ReadWrite, PixelFormat.Format32bppArgb);
            Is("lock-converts", Marshal.ReadInt32(d.Scan0, d.Stride * 2 + 4), Red);
            Marshal.WriteInt32(d.Scan0, 0, Blue);
            b.UnlockBits(d);
            Is("unlock-writes", At(b, 0, 0), Blue);
            b.SetResolution(192, 96);
            Is("resolution", b.HorizontalResolution + "," + b.VerticalResolution, "192,96");
            using (var part = b.Clone(new Rectangle(1, 2, 2, 2), PixelFormat.Format32bppArgb))
                Is("clone-area", part.Width == 2 && At(part, 0, 0) == Red, true);
            using (var part = b.Clone(new RectangleF(0, 0, 2, 2), b.PixelFormat))
                Is("clone-area-float", part.PixelFormat == PixelFormat.Format24bppRgb && At(part, 0, 0) == Blue, true);
            using (var all = (Bitmap)b.Clone())
            {
                b.SetPixel(0, 0, Color.White);
                Is("clone-own-pixels", At(all, 0, 0), Blue);
            }
            var unit = GraphicsUnit.World;
            Is("bounds", b.GetBounds(ref unit) + "," + unit, new RectangleF(0, 0, 4, 4) + ",Pixel");
            Is("dimension", b.PhysicalDimension, new SizeF(4, 4));
            Is("raw-format", b.RawFormat.Guid, ImageFormat.MemoryBmp.Guid);
            Is("frames", b.GetFrameCount(new FrameDimension(b.FrameDimensionsList[0])), 1);
            Is("select-frame", b.SelectActiveFrame(new FrameDimension(b.FrameDimensionsList[0]), 0), 0);
        }
        using (var p = new Bitmap(2, 1, PixelFormat.Format8bppIndexed))
        {
            var colours = p.Palette;
            colours.Entries[3] = Color.Lime;
            p.Palette = colours;
            var d = p.LockBits(new Rectangle(0, 0, 2, 1), ImageLockMode.WriteOnly, p.PixelFormat);
            Marshal.WriteByte(d.Scan0, 1, 3);
            p.UnlockBits(d);
            Is("palette", At(p, 1, 0), Lime);
            Throws<Exception>("indexed-graphics", () => { try { Graphics.FromImage(p); } catch { throw new Exception(); } });
        }
    }

    static void Pictures()
    {
        var file = new MemoryStream();
        using (var b = Filled(3, 2, Color.Red))
        {
            b.SetPixel(2, 1, Color.FromArgb(128, 0, 0, 255));
            var name = Path.Combine(Path.GetTempPath(), "m11_dotnet_drawing.png");
            b.Save(name, ImageFormat.Png);
            using (var again = new Bitmap(name))
                Is("png-file", again.Size == b.Size && again.RawFormat.Guid == ImageFormat.Png.Guid && At(again, 0, 0) == Red, true);
            using (var again = Image.FromFile(name)) Is("image-from-file", again.Width, 3);
            var bytes = File.ReadAllBytes(name);
            file.Write(bytes, 0, bytes.Length);
            File.Delete(name);
        }
        file.Position = 0;
        using (var b = new Bitmap(file))
        {
            Is("png-stream-alpha", b.GetPixel(2, 1).A, (byte)128);
        }
        Throws<ArgumentException>("not-a-picture", () => Image.FromStream(new MemoryStream(new byte[] { 1, 2, 3, 4 })));
        using (var small = Bitmap.FromHicon(SystemIcons.Application.Handle)) Is("from-icon", small.Size, SystemIcons.Application.Size);
    }

    static void Images()
    {
        using (var two = new Bitmap(2, 1))
        using (var b = Filled(12, 6, Color.White))
        using (var g = Graphics.FromImage(b))
        {
            two.SetPixel(0, 0, Color.Red);
            two.SetPixel(1, 0, Color.Blue);
            two.SetResolution(g.DpiX, g.DpiY);
            g.InterpolationMode = InterpolationMode.NearestNeighbor;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            g.DrawImage(two, 0, 0);
            Is("draw-image", At(b, 0, 0) == Red && At(b, 1, 0) == Blue && At(b, 2, 0) == White, true);
            g.DrawImage(two, new RectangleF(0, 1, 4, 2));
            Is("draw-image-stretched", At(b, 1, 2) == Red && At(b, 2, 2) == Blue, true);
            g.DrawImage(two, new Rectangle(5, 0, 2, 2), 1, 0, 1, 1, GraphicsUnit.Pixel);
            Is("draw-image-part", At(b, 5, 0) == Blue && At(b, 6, 1) == Blue, true);
            using (var a = new ImageAttributes())
            {
                var swap = new ColorMatrix(new[] {
                    new float[] { 0, 0, 1, 0, 0 }, new float[] { 0, 1, 0, 0, 0 }, new float[] { 1, 0, 0, 0, 0 },
                    new float[] { 0, 0, 0, 1, 0 }, new float[] { 0, 0, 0, 0, 1 } });
                a.SetColorMatrix(swap);
                g.DrawImage(two, new Rectangle(8, 0, 2, 1), 0, 0, 2, 1, GraphicsUnit.Pixel, a);
                Is("colour-matrix", At(b, 8, 0) == Blue && At(b, 9, 0) == Red, true);
            }
            using (var a = new ImageAttributes())
            {
                a.SetColorKey(Color.Red, Color.Red);
                using (var c = (ImageAttributes)a.Clone())
                    g.DrawImage(two, new Rectangle(8, 2, 2, 1), 0, 0, 2, 1, GraphicsUnit.Pixel, c);
                Is("colour-key", At(b, 8, 2) == White && At(b, 9, 2) == Blue, true);
            }
            using (var t = new TextureBrush(two))
            {
                Is("texture-wrap", t.WrapMode, WrapMode.Tile);
                g.FillRectangle(t, 0, 4, 4, 1);
                Is("texture-tiles", At(b, 2, 4) == Red && At(b, 3, 4) == Blue, true);
                t.WrapMode = WrapMode.Clamp;
                g.FillRectangle(t, 5, 4, 4, 1);
                Is("texture-clamp", At(b, 6, 4), White);
                t.WrapMode = WrapMode.TileFlipX;
                t.TranslateTransform(1, 0);
                t.ScaleTransform(2, 1);
                Is("texture-transform", t.Transform.Elements[0] + "," + t.Transform.Elements[4], "2,1");
                t.ResetTransform();
                using (var c = (TextureBrush)t.Clone()) g.FillRectangle(c, 0, 5, 4, 1);
                Is("texture-flip", At(b, 2, 5) == Blue && At(b, 3, 5) == Red, true);
                using (var i = t.Image) Is("texture-image", i.Size, two.Size);
            }
            g.DrawImage(two, new RectangleF(5, 2, 2, 1), new RectangleF(1, 0, 1, 1), GraphicsUnit.Pixel);
            Is("draw-image-part-float", At(b, 5, 2) == Blue && At(b, 6, 2) == Blue, true);
            using (var a = new ImageAttributes())
            {
                a.SetColorKey(Color.Red, Color.Red);
                a.SetWrapMode(WrapMode.Tile);
                using (var t = new TextureBrush(two, new Rectangle(0, 0, 2, 1), a))
                using (var m = new Matrix(1, 0, 0, 1, 1, 0))
                {
                    t.Transform = m;
                    t.MultiplyTransform(m);
                    Is("texture-multiply", t.Transform.Elements[4], 2f);
                    g.FillRectangle(t, 0, 3, 4, 1);
                    Is("texture-attributes", At(b, 1, 3) == Blue && At(b, 2, 3) == White, true);
                }
            }
            using (var t = new TextureBrush(two, new Rectangle(1, 0, 1, 1)))
            {
                g.FillRectangle(t, 10, 4, 2, 1);
                Is("texture-part", At(b, 10, 4) == Blue && At(b, 11, 4) == Blue, true);
            }
            using (var s = new SolidBrush(Color.Red))
            using (var c = (SolidBrush)s.Clone())
            {
                s.Color = Color.Blue;
                Is("solid-clone", c.Color.ToArgb(), Red);
            }
        }
    }

    static void Text()
    {
        var sans = FontFamily.GenericSansSerif;
        Is("family", sans.Name.Length > 0 && sans.IsStyleAvailable(FontStyle.Regular), true);
        Is("generics", FontFamily.GenericSerif.Name.Length > 0 && FontFamily.GenericMonospace.Name.Length > 0, true);
        int em = sans.GetEmHeight(FontStyle.Regular), up = sans.GetCellAscent(FontStyle.Regular);
        int down = sans.GetCellDescent(FontStyle.Regular), line = sans.GetLineSpacing(FontStyle.Regular);
        Is("family-metrics", em > 0 && up > em / 2 && down > 0 && line >= em, true);
        Throws<ArgumentException>("no-such-family", () => new FontFamily("No Such Family Name"));
        using (var mine = new PrivateFontCollection())
        {
            Is("private-empty", mine.Families.Length, 0);
            Throws<FileNotFoundException>("private-no-file", () => mine.AddFontFile("no such file.ttf"));
        }
        using (var b = Filled(200, 60, Color.White))
        using (var g = Graphics.FromImage(b))
        using (var f = new Font(sans, 20, FontStyle.Bold, GraphicsUnit.Pixel))
        using (var form = new StringFormat(StringFormat.GenericTypographic))
        {
            Is("font", f.Size + "," + f.Unit + "," + f.Style + "," + f.FontFamily.Name, "20,Pixel,Bold," + sans.Name);
            float height = f.GetHeight(g);
            Is("font-height", Math.Abs(height - 20f * line / em) < 0.01f, true);
            using (var c = (Font)f.Clone()) Is("font-clone", c.Equals(f), true);
            var lf = new LogFont();
            f.ToLogFont(lf, g);
            Is("logfont", lf.lfHeight + "," + lf.lfWeight, "-20,700");
            using (var back = Font.FromLogFont(lf)) Is("from-logfont", Math.Abs(back.GetHeight(g) - height) < 0.01f, true);
            form.Alignment = StringAlignment.Center;
            form.LineAlignment = StringAlignment.Far;
            form.Trimming = StringTrimming.EllipsisCharacter;
            form.HotkeyPrefix = HotkeyPrefix.Hide;
            form.FormatFlags = StringFormatFlags.NoWrap;
            using (var c = new StringFormat(form))
                Is("format", c.Alignment + "," + c.LineAlignment + "," + c.Trimming + "," + c.HotkeyPrefix + "," + c.FormatFlags,
                    "Center,Far,EllipsisCharacter,Hide,NoWrap");
            var one = g.MeasureString("mmm", f);
            var two = g.MeasureString("mmmmmm", f);
            Is("measure", one.Width > 20 && two.Width > one.Width && one.Height >= 20, true);
            Is("measure-lines", g.MeasureString("m\nm", f).Height > one.Height * 1.5f, true);
            Is("measure-wraps", g.MeasureString("mmm mmm", f, (int)one.Width + 2).Height > one.Height * 1.5f, true);
            g.DrawString("mmm", f, Brushes.Black, new RectangleF(100, 0, 100, 60), form);
            int left = 0, right = 0;
            for (int y = 0; y < 60; y++)
                for (int x = 0; x < 200; x++)
                    if (At(b, x, y) != White) { if (x < 100) left++; else right++; }
            Is("draw-string", left == 0 && right > 0, true);
        }
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    class LogFont
    {
        public int lfHeight = 0, lfWidth = 0, lfEscapement = 0, lfOrientation = 0, lfWeight = 0;
        public byte lfItalic = 0, lfUnderline = 0, lfStrikeOut = 0, lfCharSet = 0;
        public byte lfOutPrecision = 0, lfClipPrecision = 0, lfQuality = 0, lfPitchAndFamily = 0;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string lfFaceName = null;
    }

    static int Main()
    {
        foreach (var part in new Action[] { Matrices, Regions, Clips, Shapes, Pixels, Pictures, Images, Text })
        {
            try { part(); }
            catch (Exception e) { failed++; Console.WriteLine("FAIL " + part.Method.Name + ": " + e); }
        }
        Console.WriteLine(failed == 0 ? "all ok" : "failed");
        return failed == 0 ? 0 : 1;
    }
}
