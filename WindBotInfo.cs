namespace WindBot
{
    public class WindBotInfo
    {
        public string Name { get; set; }
        public string Deck { get; set; }
        public string DeckFile { get; set; }
        public string DeckCode { get; set; }
        public string Dialog { get; set; }
        public string Host { get; set; } = "127.0.0.1";
        public int Port { get; set; } = 7911;
        public string HostInfo { get; set; } = "";
        public int Version { get; set; } = 0x1362;
        public int Hand { get; set; }
        public int Seed { get; set; }
        public bool GoFirst { get; set; }
        public bool Debug { get; set; }
        public bool Chat { get; set; } = true;
        public bool UsePreErrataEffects { get; set; }
    }
}
