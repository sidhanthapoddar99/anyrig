import { useState } from "react";
import { DAYS, KeptQuestion, Text } from "@/components/act/kept-question";
import { Button } from "@/components/ui/button";
import type { Server } from "@/lib/api";
import { readDays } from "@/lib/kept-state";

/** A copy of the server's whole disk, which stays after the server is gone. */
export function KeepDisk({ server }: { server: Server }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState(server.name);
  const [text, setText] = useState("30");
  const days = readDays(text);
  const isWhole = name.trim() !== "" && days !== null;
  return (
    <>
      <Button onClick={() => setOpen(true)}>Keep its disk</Button>
      {open && (
        <KeptQuestion
          title={`Keep the disk of ${server.name}`}
          yes="Make the snapshot"
          act={isWhole ? { act: "make-snapshot", server: server.id, name: name.trim(), days } : null}
          onNo={() => setOpen(false)}
        >
          <div className="flex flex-col gap-3">
            <Text id="kept-name" label="Name of the snapshot" value={name} onChange={setName} />
            <Text id="kept-days" label={DAYS} value={text} onChange={setText} />
          </div>
        </KeptQuestion>
      )}
    </>
  );
}
