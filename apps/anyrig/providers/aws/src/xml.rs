//! Reading the answers of EC2 and STS. A field that is missing or is something else than it should be makes the
//! whole answer unreadable, so half an answer is never taken for a whole one.

use roxmltree::{Document, Node};

/// What is wrong with an answer.
pub(crate) type Unreadable = String;

pub(crate) fn root<'a>(
    document: &'a Document<'a>,
    action: &str,
) -> Result<Node<'a, 'a>, Unreadable> {
    named(document, &format!("{action}Response"))
}

/// The first entry, when it has this name.
pub(crate) fn named<'a>(
    document: &'a Document<'a>,
    expected: &str,
) -> Result<Node<'a, 'a>, Unreadable> {
    let root = document.root_element();
    if root.tag_name().name() == expected {
        Ok(root)
    } else {
        Err(format!("it begins with {}", root.tag_name().name()))
    }
}

pub(crate) fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children()
        .find(|child| child.tag_name().name() == name)
}

/// The text at the end of this path, when there is one.
pub(crate) fn text<'a>(node: Node<'a, 'a>, path: &str) -> Option<&'a str> {
    let last = path.split('/').try_fold(node, child)?;
    last.text().map(str::trim).filter(|text| !text.is_empty())
}

pub(crate) fn needed<'a>(node: Node<'a, 'a>, path: &str) -> Result<&'a str, Unreadable> {
    text(node, path).ok_or_else(|| format!("it has no {path}"))
}

/// The entries of a list, which has to be there even when it is empty.
pub(crate) fn items<'a>(node: Node<'a, 'a>, name: &str) -> Result<Vec<Node<'a, 'a>>, Unreadable> {
    let list = child(node, name).ok_or_else(|| format!("it has no {name}"))?;
    let items = list
        .children()
        .filter(|child| child.tag_name().name() == "item");
    Ok(items.collect())
}

/// The entries with this name directly below, for an answer that has no list around them. None is an empty list.
pub(crate) fn each<'a>(node: Node<'a, 'a>, name: &str) -> impl Iterator<Item = Node<'a, 'a>> {
    let children = node.children().collect::<Vec<_>>().into_iter();
    children.filter(move |child| child.tag_name().name() == name)
}

/// A text inside XML that is sent.
pub(crate) fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A field that is only ever `true` or `false`.
pub(crate) fn flag(node: Node<'_, '_>, path: &str) -> Result<bool, Unreadable> {
    let text = needed(node, path)?;
    text.parse().map_err(|_| format!("its {path} is {text}"))
}
