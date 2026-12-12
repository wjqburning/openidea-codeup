# Codeup plugin backlog

This backlog covers the developer workflow for creating, reviewing and merging
Codeup merge requests in OpenIDEA. The API inventory includes every method in
the [Codeup OAPI merge request index](https://help.aliyun.com/zh/yunxiao/developer-reference/merge-request-1/).
Items marked **Reference** or **Legacy** are tracked for coverage and are outside
the implementation checklist.

Write requests have been tested against mock responses. Live verification has
covered opening and cancelling the comment and reply dialogs.

## Next up

- [x] **Create a merge request.** Add a native Codeup action that lets the
  developer pick branches, edit the title and description, and add reviewers,
  labels, and work items. Support the WIP title convention and optional AI review.
  Offer recent reviewers, Markdown preview, repository templates, and scoped
  project work item search. After submission, open the returned MR and refresh
  **Created by me**.
- [ ] **Verify review writes on a test MR.** Verify the result of inline comments,
  replies, thread resolutions, and both review outcomes in the plugin and Codeup.
- [ ] **Verify MR changes on disposable requests.** Check editing, reviewer
  changes, labels, work item links, closing, reopening and merging.
  Cover permission errors and stale review versions.

## Complete the developer workflow

- [ ] Open a request by its Codeup business ID when following an MR link.
- [x] Add an optional review message and a **Not pass** review action.
- [ ] Save draft comments and submit them together with a review.
- [ ] Edit and delete permitted comments and reopen resolved discussions.
- [x] Edit an MR's title, description, and reviewers.
- [x] Close and reopen MRs.
- [x] Merge an MR. Show the target branch, the latest conflict and required
  check status, and the allowed merge methods before confirmation.

## Codeup OpenAPI method inventory

The routes below use the central API. Individual documents also describe
regional variants when available.

| Prefix | Route |
| --- | --- |
| `O` | `/oapi/v1/codeup/organizations/{organizationId}` |
| `R` | `O/repositories/{repositoryId}` |
| `M` | `R/changeRequests/{localId}` |

### Read and compare

| Official method | HTTP route | Capability | Plugin coverage |
| --- | --- | --- | --- |
| [`ListChangeRequests`](https://help.aliyun.com/zh/yunxiao/developer-reference/listchangerequests-query-the-list-of-merge-requests) | `GET O/changeRequests` | Filter, search, sort, and page through MRs. | Integrated. The panel exposes All, Needs my review, Created by me, title search, and automatic paging on scroll. |
| [`GetChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/getchangerequest-query-merge-request) | `GET M` | Load MR details, participants, review state, conflicts, and counts. | Integrated. |
| [`GetChangeRequestByBizId`](https://help.aliyun.com/zh/yunxiao/developer-reference/getchangerequestbybizid) | `GET O/changeRequests/{mrBizId}` | Load an MR by its business ID at organization scope. | Backlog. Useful for opening MR links addressed by business ID. |
| [`GetChangeRequestTree`](https://help.aliyun.com/zh/yunxiao/developer-reference/getchangerequesttree-queries-the-change-file-tree-for-merge-requests) | `GET M/diffs/changeTree` | Load changed paths, line counts, and old and new object IDs. | Integrated. |
| [`ListChangeRequestPatchSets`](https://help.aliyun.com/zh/yunxiao/developer-reference/listchangerequestpatchsets-query-the-list-of-merge-request-versions) | `GET M/diffs/patches` | List the source and target review versions. | Integrated. |
| [`ListChangeRequestCICheckList`](https://help.aliyun.com/zh/yunxiao/developer-reference/listchangerequestcichicklist-query-merge-request-ci-automated-check-list) | `GET M/ciCheckList` | Load review checks for a patch set. | Integrated for displaying checks. |

### Comments and review

| Official method | HTTP route | Capability | Plugin coverage |
| --- | --- | --- | --- |
| [`ListMergeRequestComments`](https://help.aliyun.com/zh/yunxiao/developer-reference/listmergerequestcomments) | `POST M/comments/list` | Query inline and general comments by publication or resolution state. | Partial. Published comments and unresolved threads are visible. Drafts are pending. |
| [`CreateChangeRequestComment`](https://help.aliyun.com/zh/yunxiao/developer-reference/createchangerequestcomment) | `POST M/comments` | Publish inline or general comments, reply to a thread, or save a draft. | Partial. Published inline comments, general comments and replies work. Drafts are pending. |
| [`UpdateChangeRequestComment`](https://help.aliyun.com/zh/yunxiao/developer-reference/updatechangerequestcomment) | `PUT M/comments/{commentBizId}` | Edit comment text or change resolution state. | Partial. Resolve is integrated. Editing and reopening a resolved discussion are pending. |
| [`DeleteChangeRequestComment`](https://help.aliyun.com/zh/yunxiao/developer-reference/deletechangerequestcomment) | `DELETE M/comments/{commentBizId}` | Delete a comment the account is allowed to delete. | Backlog. |
| [`ReviewChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/reviewchangerequest-review-merge-request) | `POST M/review` | Submit a pass or a fail, attach a review message, or submit draft comments. | Partial. Pass, fail and review messages are integrated. Draft submission is pending. |

### Merge request lifecycle

| Official method | HTTP route | Capability | Plugin coverage |
| --- | --- | --- | --- |
| [`CreateChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/createchangerequest-create-merge-request) | `POST R/changeRequests` | Create an MR with source and target branches, a title, and optional description and reviewers. | Integrated for two branches in the current repository. |
| [`UpdateChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/updatechangerequest-update-merge-request-basic-information) | `PUT M` | Update the title or description of an MR. | Integrated. |
| [`UpdateChangeRequestRelatedPerson`](https://help.aliyun.com/zh/yunxiao/developer-reference/update-merge-request-stakeholders) | `POST M/person/{type}` | Update the MR's reviewers or subscribers. | Reviewers integrated. Subscriber management is reference only. |
| [`CloseChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/closechangerequest-close-merge-request) | `POST M/close` | Close an MR. | Integrated. |
| [`ReopenChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/reopenchangerequest-reopen-merge-request) | `POST M/reopen` | Reopen a closed MR. | Integrated. |
| [`MergeChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/mergechangerequest-merge-merge-request) | `POST M/merge` | Merge using a supported strategy. The API can request deleting the source branch afterwards. | Merge integrated. Source branch deletion is reference only. |

### Other methods in the official MR index

| Official method | HTTP route | Capability | Plugin coverage |
| --- | --- | --- | --- |
| [`GetChangeRequestLabels`](https://help.aliyun.com/zh/yunxiao/developer-reference/getchangerequestlabels) | `GET M/labels` | Read the labels on an MR. | Integrated for retrying label attachment after creation. |
| [`AttachLabelsToChangeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/attachlabelstochangerquest) | `POST M/labels` | Associate labels with an MR. | Integrated for labels chosen during creation. |
| [`GetMergeRequest`](https://help.aliyun.com/zh/yunxiao/developer-reference/getmergerequest-query-merge-request-old) | `GET R/mergeRequests/{iid}` | Read an MR by repository and IID using the old OAPI. | Legacy. The plugin uses GetChangeRequest. |
| [`ListMergeRequests`](https://help.aliyun.com/zh/yunxiao/developer-reference/listmergerequests-query-the-list-of-merge-requests-old) | `GET O/mergeRequests` | List MRs through the old OAPI. | Legacy. The plugin uses ListChangeRequests. |

## Supporting developer APIs

| Official method | HTTP route | Plugin coverage |
| --- | --- | --- |
| [`GetRepository`](https://help.aliyun.com/zh/yunxiao/developer-reference/getrepository-query-the-code-base) | `GET R` | Integrated for locating the Codeup repository from its path. |
| [`GetCompare`](https://help.aliyun.com/zh/yunxiao/developer-reference/getcompare) | `GET R/compares` | Integrated for listing commits and previewing file changes before MR creation, comparing revisions, listing commits in an MR, and locating candidates for the review base. |
| [`GetFileBlobs`](https://help.aliyun.com/zh/yunxiao/developer-reference/getfileblobs) | `GET R/files/{path}?ref={ref}` | Integrated. Diff verifies the returned file object IDs. |
| [`GetProjectLabels`](https://help.aliyun.com/zh/yunxiao/developer-reference/getprojectlabels) | `GET R/labels` | Integrated for choosing labels during creation. |
| [`GetWorkitem`](https://help.aliyun.com/zh/yunxiao/developer-reference/getworkitem) | `GET /oapi/v1/projex/organizations/{organizationId}/workitems/{id}` | Integrated for verifying work item URLs and IDs during creation. |
| [`ListBranches`](https://help.aliyun.com/zh/yunxiao/developer-reference/listbranches-query-the-list-of-branches) | `GET R/branches` | Integrated for the remote branch picker. |
| [`GetBranch`](https://help.aliyun.com/zh/yunxiao/developer-reference/getbranch-query-branch-information) | `GET R/branches/{branchName}` | Reference for verifying a selected branch. |
| [`ListMergeRequestFilesReads`](https://help.aliyun.com/zh/yunxiao/developer-reference/api-devops-2021-06-25-listmergerequestfilesreads) | See the DevOps 2021-06-25 API | Reference. This endpoint lists users who have read changed files. |

The separate [DevOps 2021-06-25 MR API directory](https://help.aliyun.com/zh/yunxiao/developer-reference/api-devops-2021-06-25-dir-merge-request/)
also lists `GetMergeRequest`, `ListMergeRequests`, `CreateMergeRequest`,
`UpdateMergeRequest`, `UpdateMergeRequestPersonnel`, `MergeMergeRequest`,
`ReviewMergeRequest`, `CloseMergeRequest`, `ReopenMergeRequest`,
`ListMergeRequestPatchSets`, `GetMergeRequestChangeTree`,
`ListMergeRequestFilesReads`, `ListMergeRequestComments` and `CreateComment`.
These names refer to that API family. The plugin's existing implementation uses
the Codeup OAPI routes in the tables above.
