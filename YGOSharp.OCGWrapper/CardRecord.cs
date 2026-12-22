using System;
using System.Runtime.InteropServices;
using System.Text;

namespace YGOSharp.OCGWrapper
{
    // Borrowed from Rust only for the duration of windbot_load_cards.
    [StructLayout(LayoutKind.Sequential)]
    internal unsafe struct CardText
    {
        public byte* Data;
        public UIntPtr Length;

        public string Copy()
        {
            int length = checked((int)Length.ToUInt64());
            if (length == 0)
                return String.Empty;
            if (Data == null)
                throw new ArgumentException("Missing card text.");
            return Encoding.UTF8.GetString(Data, length);
        }
    }

    // Keep this layout in sync with ffi::CardRecord in rust/windbot/src/lib.rs.
    [StructLayout(LayoutKind.Sequential)]
    internal unsafe struct CardRecord
    {
        public CardText Name;
        public CardText Description;
        public CardText* Hint;
        public ushort* Setcode;
        public uint Code;
        public uint Alias;
        public uint CardType;
        public uint Level;
        public uint Attribute;
        public uint Race;
        public int Attack;
        public int Defense;
        public uint LScale;
        public uint RScale;
        public uint LinkMarker;
        public uint Category;
        public byte Ot;

        public string[] CopyHints()
        {
            string[] hints = new string[16];
            for (int i = 0; i < hints.Length; ++i)
                hints[i] = Hint[i].Copy();
            return hints;
        }
    }
}
