import 'package:flutter/widgets.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Semantic icon registry for the mobile companion. Glyphs match the desktop
/// `AleraIcons` set (Lucide) so workspace rows stay visually consistent.
abstract final class const AleraIcons._() {
  static const IconData queuedMessage = LucideIcons.listEnd;
  static const IconData steer = LucideIcons.cornerDownRight;
  static const IconData close = LucideIcons.x;
  static const IconData more = LucideIcons.ellipsisVertical;
  static const IconData chevronUp = LucideIcons.chevronUp;
  static const IconData chevronDown = LucideIcons.chevronDown;
  static const IconData chevronRight = LucideIcons.chevronRight;
  static const IconData pin = LucideIcons.pin;
  static const IconData pinOff = LucideIcons.pinOff;
  static const IconData folderSpecial = LucideIcons.folderGit2;
  static const IconData host = LucideIcons.server;
  static const IconData pairedDevices = LucideIcons.monitorSmartphone;
  static const IconData qrCode = LucideIcons.qrCode;
  static const IconData enterKey = LucideIcons.cornerDownLeft;
  static const IconData textOnly = LucideIcons.type;
  static const IconData searchEmpty = LucideIcons.searchX;
  static const IconData loadFailed = LucideIcons.circleAlert;
  static const IconData tag = LucideIcons.tag;
  // Workspace sections group workspaces; they are not filesystem folders.
  static const IconData section = LucideIcons.layers;
  static const IconData sectionOff = LucideIcons.layersMinus;
  static const IconData workspaceMain = LucideIcons.home;
  static const IconData workspaceChildren = LucideIcons.workflow;
  static const IconData split = LucideIcons.split;
  static const IconData gitBranch = LucideIcons.gitBranch;
  static const IconData gitFork = LucideIcons.gitFork;
  static const IconData success = LucideIcons.circleCheck;
  static const IconData check = LucideIcons.check;
  static const IconData notifications = LucideIcons.bell;
  static const IconData cancel = LucideIcons.circleX;
  static const IconData sync = LucideIcons.refreshCw;
  static const IconData search = LucideIcons.search;
  static const IconData tune = LucideIcons.slidersHorizontal;
  static const IconData settings = LucideIcons.settings;
  static const IconData add = LucideIcons.plus;
  static const IconData edit = LucideIcons.pencil;
  static const IconData dragHandle = LucideIcons.gripVertical;
  static const IconData delete = LucideIcons.trash2;
  static const IconData copy = LucideIcons.copy;
  static const IconData paste = LucideIcons.clipboard;
  static const IconData refresh = LucideIcons.refreshCw;
  static const IconData loading = LucideIcons.loaderCircle;
  static const IconData info = LucideIcons.info;
  static const IconData warning = LucideIcons.triangleAlert;
  static const IconData circle = LucideIcons.circle;
  static const IconData link = LucideIcons.link;
  static const IconData unlink = LucideIcons.unlink;
  static const IconData issueOpen = LucideIcons.circleDot;
  static const IconData issueClosed = LucideIcons.circleCheckBig;
  static const IconData issueUnknown = LucideIcons.circleDashed;
  static const IconData external = LucideIcons.externalLink;
  static const IconData theme = LucideIcons.moon;
  static const IconData workspaces = LucideIcons.folders;
  static const IconData terminal = LucideIcons.terminal;
  static const IconData files = LucideIcons.files;
  static const IconData gitPullRequest = LucideIcons.gitPullRequest;
  static const IconData gitPullRequestClosed = LucideIcons.gitPullRequestClosed;
  static const IconData gitPullRequestDraft = LucideIcons.gitPullRequestDraft;
  static const IconData gitMerge = LucideIcons.gitMerge;
  static const IconData gitCompare = LucideIcons.gitCompare;
  static const IconData reply = LucideIcons.reply;
  static const IconData sparkles = LucideIcons.sparkles;
  static const IconData listView = LucideIcons.list;
  static const IconData treeView = LucideIcons.gitGraph;
  static const IconData expandAll = LucideIcons.chevronsUpDown;
  static const IconData collapseAll = LucideIcons.chevronsDownUp;
  static const IconData findReplace = LucideIcons.replace;
  static const IconData replaceAll = LucideIcons.replaceAll;
  static const IconData visible = LucideIcons.eye;
  static const IconData hidden = LucideIcons.eyeOff;
  static const IconData filter = LucideIcons.listFilter;
  static const IconData groupByArea = LucideIcons.layoutGrid;
  static const IconData ungrouped = LucideIcons.tableOfContents;
  static const IconData viewImage = LucideIcons.image;
  static const IconData share = LucideIcons.share2;
  static const IconData saveImage = LucideIcons.imageDown;
  static const IconData favorite = LucideIcons.star;
  static const IconData quote = LucideIcons.textQuote;
  static const IconData imageError = LucideIcons.imageOff;
  static const IconData sourceView = LucideIcons.code;
  static const IconData code = LucideIcons.code;
  static const IconData markdownPreview = LucideIcons.eye;
  static const IconData audio = LucideIcons.audioLines;
  static const IconData mic = LucideIcons.mic;
  static const IconData stop = LucideIcons.circleStop;
  static const IconData folder = LucideIcons.folder;
  static const IconData folderOpen = LucideIcons.folderOpen;
  static const IconData folderOff = LucideIcons.folderX;
  static const IconData file = LucideIcons.fileText;
  static const IconData fileGeneric = LucideIcons.file;
  static const IconData attach = LucideIcons.paperclip;
  static const IconData agent = LucideIcons.bot;
  // Back from a native sub-agent to the chat or sub-agent that started it.
  static const IconData openParent = LucideIcons.cornerLeftUp;
  // Stops one running sub-agent, as the desktop's square stop glyph.
  static const IconData stopSubagent = LucideIcons.square;
  // A provider-native workflow: a script running sub-agents in phases.
  static const IconData workflow = LucideIcons.workflow;
  // A slash command the chat agent advertises, in the composer `/` menu.
  static const IconData agentCommand = LucideIcons.squareSlash;
  // A skill the chat agent offers, as on the desktop.
  static const IconData skill = LucideIcons.box;
  static const IconData plan = LucideIcons.lightbulb;
  // The objective an agent keeps working toward (Codex `/goal`).
  static const IconData goal = LucideIcons.goal;
  static const IconData quota = LucideIcons.gauge;
  static const IconData cloudOff = LucideIcons.cloudOff;
  static const IconData systemUpdate = LucideIcons.download;
  static const IconData contextCompact = LucideIcons.foldHorizontal;
  static const IconData review = LucideIcons.fileSearch;
  static const IconData tool = LucideIcons.wrench;
  static const IconData public = LucideIcons.globe;
  static const IconData comment = LucideIcons.messageSquare;
  static const IconData inbox = LucideIcons.inbox;
  static const IconData send = LucideIcons.send;
  static const IconData restore = LucideIcons.history;

  // Source control actions
  static const IconData gitCommit = LucideIcons.gitCommitHorizontal;
  static const IconData gitAmend = LucideIcons.penLine;
  static const IconData gitStage = LucideIcons.plus;
  static const IconData gitUnstage = LucideIcons.minus;
  static const IconData gitDiscard = LucideIcons.undo2;
  static const IconData gitFetch = LucideIcons.cloudDownload;
  static const IconData gitPull = LucideIcons.arrowDownToLine;
  static const IconData gitPush = LucideIcons.arrowUpFromLine;
  static const IconData gitSync = LucideIcons.arrowUpDown;
  static const IconData gitPublish = LucideIcons.cloudUpload;
  static const IconData gitStash = LucideIcons.archive;
  static const IconData gitStashPop = LucideIcons.archiveRestore;
  static const IconData archive = LucideIcons.archive;
  static const IconData unarchive = LucideIcons.archiveRestore;
  static const IconData generate = LucideIcons.sparkles;
  // Automations, matching the desktop glyphs.
  static const IconData schedule = LucideIcons.calendarClock;
  static const IconData date = LucideIcons.calendar;
  static const IconData time = LucideIcons.clock;
  static const IconData play = LucideIcons.play;
  static const IconData pause = LucideIcons.pause;
  static const IconData account = LucideIcons.userRound;
  static const IconData tab = LucideIcons.arrowRightToLine;
}
