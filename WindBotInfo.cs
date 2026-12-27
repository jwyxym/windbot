using System;
using System.Text.Json.Serialization;

namespace WindBot
{
    [JsonConverter(typeof(JsonStringEnumConverter<DebugLogSaveMode>))]
    public enum DebugLogSaveMode
    {
        All,
        Error,
        Warning,
        None
    }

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
        public bool DebugPrintToConsole { get; set; } = true;
        public DebugLogSaveMode DebugLogSave { get; set; } = DebugLogSaveMode.All;
        public bool DebugLogCache { get; set; }
        public int DebugLogCacheMaxMiB { get; set; } = 128;
        public int DebugLogCacheMaxCount { get; set; } = 2000;
        public int DebugLogCacheLifetimeSeconds { get; set; } = 600;
        public int DebugLogCacheCleanupIntervalSeconds { get; set; } = 30;
        public int DebugLogSpillThresholdMiB { get; set; } = 2;
        public string DebugLogDirectory { get; set; } = "Logs";
        internal Game.DuelLogCache.Entry LogEntry { get; set; }

        internal void ValidateLogging()
        {
            if (DebugLogCacheMaxMiB <= 0 || DebugLogCacheMaxCount <= 0 || DebugLogCacheLifetimeSeconds <= 0
                || DebugLogCacheCleanupIntervalSeconds <= 0 || DebugLogCacheCleanupIntervalSeconds > int.MaxValue / 1000
                || DebugLogSpillThresholdMiB <= 0 || DebugLogSpillThresholdMiB > 1024 || string.IsNullOrWhiteSpace(DebugLogDirectory))
                throw new ArgumentException("Invalid duel log settings.");
        }

        public bool Chat { get; set; } = true;
        public bool UsePreErrataEffects { get; set; }
    }
}
