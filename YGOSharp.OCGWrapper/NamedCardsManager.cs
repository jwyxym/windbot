using System;
using System.Collections.Generic;
using System.Linq;

namespace YGOSharp.OCGWrapper
{
    public static class NamedCardsManager
    {
        private static IDictionary<int, NamedCard> _cards = new Dictionary<int, NamedCard>();

        public static bool IsInitialized { get { return _cards.Count > 0; } }

        internal static unsafe void Init(IntPtr data, UIntPtr count, UIntPtr stride)
        {
            if (stride.ToUInt64() != (ulong)sizeof(CardRecord))
                throw new ArgumentException("Incompatible WindBot card record size.");
            int length = checked((int)count.ToUInt64());
            if (length == 0 || data == IntPtr.Zero)
                throw new ArgumentException("The card collection must not be empty.");

            var records = new ReadOnlySpan<CardRecord>(data.ToPointer(), length);
            var cards = new Dictionary<int, NamedCard>(length);
            foreach (CardRecord record in records)
            {
                if (record.Code == 0 || record.Code > Int32.MaxValue
                    || record.Alias > Int32.MaxValue || record.Level > 255
                    || record.LScale > 255 || record.RScale > 255
                    || record.Setcode == null || record.Hint == null)
                    throw new ArgumentException("Invalid ygopro_cdb_reader::Card record.");
                NamedCard card = new NamedCard(record);
                cards[card.Id] = card;
            }
            // Publish only after the entire batch has been validated and copied.
            _cards = cards;
        }

        internal static NamedCard GetCard(int id)
        {
            NamedCard card;
            return _cards.TryGetValue(id, out card) ? card : null;
        }

        public static IList<NamedCard> GetAllCards()
        {
            return _cards.Values.ToList();
        }
    }
}
