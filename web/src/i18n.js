// English is the source language; its text is the key of each translation.
export const FR = {
  'Super-Fast-Kanban': 'Super-Fast-Kanban',
  'A kanban in a text file': 'Un kanban dans un fichier texte',
  'Create a board, share its link, edit it together. No account needed.':
    'Créez un tableau, partagez son lien, modifiez-le à plusieurs. Aucun compte nécessaire.',
  'Create a board': 'Créer un tableau',
  'Or open a board with its link or code, such as abc1-def2-ghi3':
    'Ou ouvrez un tableau avec son lien ou son code, comme abc1-def2-ghi3',
  'Open': 'Ouvrir',
  'Day theme': 'Thème jour',
  'Night theme': 'Thème nuit',
  'Swagger / API': 'Swagger / API',
  'GitHub': 'GitHub',
  'This is not a board link. It ends with a code such as abc1-def2-ghi3.':
    'Ce n’est pas un lien de tableau. Il se termine par un code comme abc1-def2-ghi3.',
  'People online': 'Personnes connectées',
  'Your name': 'Votre nom',
  'Users': 'Utilisateurs',
  'You': 'Vous',
  'Cards: {}': 'Cartes : {}',
  'Name changed': 'Nom changé',
  'Copy link': 'Copier le lien',
  'View': 'Affichage',
  'Board': 'Tableau',
  'Text': 'Texte',
  'New column': 'Nouvelle colonne',
  'New Kanban': 'Nouveau Kanban',
  'To do': 'À faire',
  'First card': 'Première carte',
  'In progress': 'En cours',
  'Done': 'Terminé',
  'Too many boards created in a row. Try again in a minute.':
    'Trop de tableaux créés à la suite. Réessayez dans une minute.',
  'The server could not create the board. Try again later.':
    'Le serveur n’a pas pu créer le tableau. Réessayez plus tard.',
  'Server unreachable. Check your connection and try again.':
    'Serveur injoignable. Vérifiez votre connexion et réessayez.',
  'This board does not exist. Check the link, or create a new board.':
    'Ce tableau n’existe pas. Vérifiez le lien, ou créez un nouveau tableau.',
  'The board could not be opened. Reload the page in a moment.':
    'Le tableau n’a pas pu être ouvert. Rechargez la page dans un instant.',
  'Server unreachable. Check your connection and reload the page.':
    'Serveur injoignable. Vérifiez votre connexion et rechargez la page.',
  'Board text': 'Texte du tableau',
  'Your name could not be changed.': 'Le nom n’a pas pu être changé.',
  'Online': 'En ligne',
  'Board full: your latest additions are not shared. Delete some text.':
    'Tableau plein : vos derniers ajouts ne sont pas partagés. Supprimez du texte.',
  'Offline: your changes will be sent when you reconnect':
    'Hors ligne : vos modifications seront envoyées à la reconnexion',
  'Connecting…': 'Connexion…',
  'Link copied': 'Lien copié',
  'Cannot copy here: copy the address from your browser':
    'Copie impossible ici : copiez l’adresse du navigateur',
  'Untitled': 'Sans titre',
  'Done: {}': 'Terminé : {}',
  'Both': 'Les deux',
  'Undo': 'Annuler',
  'Edit': 'Modifier',
  'Rename': 'Renommer',
  'Delete': 'Supprimer',
  'Delete column and its cards': 'Supprimer la colonne et ses cartes',
  'Move to {}': 'Déplacer vers {}',
  'See in the text': 'Voir dans le texte',
  'Actions: {}': 'Actions : {}',
  'Title': 'Titre',
  'Description': 'Description',
  'Save': 'Enregistrer',
  'Cancel': 'Annuler',
  'Assign…': 'Assigner…',
  'Assign to…': 'Assigner à…',
  'Assigned to': 'Assignée à',
  'Remove {}': 'Retirer {}',
  'Add a subtask': 'Ajouter une sous-tâche',
  'Subtasks: {}': 'Sous-tâches : {}',
  'Subtask added': 'Sous-tâche ajoutée',
  'Subtask changed': 'Sous-tâche modifiée',
  'Subtask deleted': 'Sous-tâche supprimée',
  'Card added': 'Carte ajoutée',
  'Card changed': 'Carte modifiée',
  'Card moved to {}': 'Carte déplacée vers {}',
  'Card deleted': 'Carte supprimée',
  'Column added': 'Colonne ajoutée',
  'Column renamed': 'Colonne renommée',
  'Column deleted': 'Colonne supprimée',
  'Board renamed': 'Tableau renommé',
  'Someone moved or deleted this card. Saving will add it again.':
    'Quelqu’un a déplacé ou supprimé cette carte. L’enregistrer l’ajoutera de nouveau.',
  'Add a card': 'Ajouter une carte',
  'Add a card to {}': 'Ajouter une carte dans {}',
  'The board only reads markdown for now. Edit this org-mode file in the text.':
    'Le tableau ne lit que le markdown pour l’instant. Ce fichier org-mode se modifie dans le texte.',
  'Add a column here, or write “## To do” in the text.':
    'Ajoutez une colonne ici, ou écrivez « ## À faire » dans le texte.',
  'Loading…': 'Chargement…',
}

const french = globalThis.navigator?.language?.startsWith('fr')

export const t = (text, value) => {
  const found = (french && FR[text]) || text
  // A function, because `$` is special in a replacement string.
  return value === undefined ? found : found.replace('{}', () => value)
}

/** Translates the static page, before anything is drawn in it. */
export function translatePage() {
  if (!french) return
  document.documentElement.lang = 'fr'
  for (const node of document.querySelectorAll('body *')) {
    for (const name of ['aria-label', 'placeholder']) {
      if (node.hasAttribute(name)) node.setAttribute(name, t(node.getAttribute(name)))
    }
    if (!node.children.length && node.textContent) node.textContent = t(node.textContent)
  }
}
