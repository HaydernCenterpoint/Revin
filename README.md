# Revin

Run coding agents from one desktop workspace. Start with a draft, hand off a task to another agent, then review the changes alongside the code.

**[Download for Windows x64](https://github.com/HaydernCenterpoint/Revin/releases/latest/download/RevinSetup.exe)** &nbsp; / &nbsp; [Windows ARM64, macOS and Linux](https://github.com/HaydernCenterpoint/Revin/releases/latest) &nbsp; / &nbsp; [Handbook](GUIDE.md) &nbsp; / &nbsp; [Build from source](GUIDE.md#install)

[![Revin 0.2.10 feature tour cover](assets/readme/tour.webp)](https://github.com/HaydernCenterpoint/Revin/releases/download/v0.2.10/Revin-demo.mp4)

[Watch the 57-second feature tour (1080p MP4)](https://github.com/HaydernCenterpoint/Revin/releases/download/v0.2.10/Revin-demo.mp4)

This is the original release channel. [SuperRevin](https://github.com/HaydernCenterpoint/SuperRevin) installs separately.

## Try a first task

1. Choose **ChatGPT** to connect through Codex, **Devin** for the local CLI, or **Devin Cloud** for a hosted session. You can also [bring your own model](GUIDE.md#with-your-own-model).
2. Select a trusted project folder below the composer. Try this read-only request:

   > Find where this project parses configuration. Show me one test that covers a missing value. Don't change any files.

3. Check the selected agent and model, then send. Open the referenced files in the editor to verify the answer.

**Prefer to speak?** Click the microphone, speak, then confirm with the checkmark. On supported Windows and Linux builds, Whisper runs locally after a one-time model download. The transcript stays in the draft until you send it. This is not ChatGPT Voice.

## Ask another agent to review

Use **Hand off to bot** to choose a second agent. Check the selected context, remove anything private and choose **Open draft**. Sending the draft uses the receiving provider's account and quota.

![Provider and model controls alongside a handoff draft](assets/readme/handoff.webp)

## Track work across agents

Set up a leader and helpers in **Leadership**. Open **Harness → Task sheet** to plan work, then switch to **Live jobs** to see which tasks are waiting, paused or ready for review. Editing the plan alone does not start a job.

![The Live jobs sheet with a parser change waiting for review](assets/readme/jobs.webp)

Check the diff and test output before accepting a result. A clean diff doesn't mean the tests passed. [Worktrees, retries and recovery](GUIDE.md#reviewing-delegated-work)

**Stepping away?** On Windows, [Focus mode](GUIDE.md#working-without-interruptions) holds notifications during games and fullscreen video. Independent jobs continue. Requests for permission wait for you.

## Before you connect

Agents can read files, run commands and make changes with the permissions you grant. Review requests carefully. Local history and provider-hosted sessions are separate. [Account setup](GUIDE.md#with-devin) · [Session storage](GUIDE.md#continuing-a-task)

Revin is an independent project, not affiliated with Cognition or OpenAI. [GPL-3.0](LICENSE) · [Development and tests](GUIDE.md#development) · [Contributors and credits](GUIDE.md#credits)
