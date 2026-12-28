// The queue of the events a script sends itself or another later (ADR 0300): a list of heap objects in the order sent.
using static Civbb.Runtime.Intrinsics;

namespace Civbb.Runtime
{
    static class Later
    {
        // One waiting call: the next, the script, the name, when it is due (seconds since load as a float's bits, or the
        // updates left) and whether that counts updates.
        const int Next = 4, Script = 8, Name = 12, Due = 16, Counts = 20, Size = 24, Max = 4096;

        // head: the root that holds the list. type: the entry of a waiting call. full: the word that says it was said.
        public static void Seconds(int head, int type, int full, int script, int name, float delay)
        {
            float due = 0f; // of 0, less or NaN: the next update
            if (delay > 0f) due = UnityEngine.Host.TimeSinceLoad() + delay;
            Add(head, type, full, script, name, Bits(due), 0);
        }

        public static void Frames(int head, int type, int full, int script, int name, int delay) =>
            Add(head, type, full, script, name, delay < 1 ? 1 : delay, 1);

        static void Add(int head, int type, int full, int script, int name, int due, int counts)
        {
            int end = head, n = 0;
            for (int p = Load(end); p != 0; p = Load(end))
            {
                end = p + Next;
                n++;
            }
            if (n >= Max)
            {
                if (Load(full) == 0) UnityEngine.Host.Log("too many delayed events");
                Store(full, 1);
                return;
            }
            int e = Heap.Object(type, Size);
            Store(e + Script, script);
            Store(e + Name, name);
            Store(e + Due, due);
            Store(e + Counts, counts);
            Store(end, e);
        }

        // Once an update: takes what is due out of the list and gives it, as a list of its own in the same order. The
        // caller walks it; nothing collects before the update ends.
        public static int Take(int head)
        {
            float now = UnityEngine.Host.TimeSinceLoad();
            int due = 0, dueEnd = 0, kept = head;
            for (int p = Load(head), next = 0; p != 0; p = next)
            {
                next = Load(p + Next);
                bool run;
                if (Load(p + Counts) == 0) run = now >= Float(Load(p + Due));
                else
                {
                    int left = Load(p + Due) - 1;
                    Store(p + Due, left);
                    run = left <= 0;
                }
                if (!run)
                {
                    Store(kept, p);
                    kept = p + Next;
                    continue;
                }
                if (due == 0) due = p;
                else Store(dueEnd + Next, p);
                dueEnd = p;
            }
            Store(kept, 0);
            if (dueEnd != 0) Store(dueEnd + Next, 0);
            return due;
        }
    }
}
